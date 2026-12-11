use std::time::{Duration, Instant};

/// DEC Mode 2026 Synchronized Output escape sequences.
pub const DEC_SYNC_BEGIN: &[u8] = b"\x1b[?2026h";
pub const DEC_SYNC_END: &[u8] = b"\x1b[?2026l";

/// Micro-batches PTY stdout over a 4–8 ms window and coalesces DEC Mode 2026
/// synchronized-output frames so TUI redraws arrive atomically in xterm.js.
pub struct PtyOutputCoalescer {
    buffer: Vec<u8>,
    in_sync_frame: bool,
    sync_started_at: Option<Instant>,
    batch_window: Duration,
    max_sync_hold: Duration,
    max_buffer_bytes: usize,
}

impl PtyOutputCoalescer {
    pub fn new() -> Self {
        Self {
            buffer: Vec::with_capacity(16 * 1024),
            in_sync_frame: false,
            sync_started_at: None,
            batch_window: Duration::from_millis(6),
            max_sync_hold: Duration::from_millis(48),
            max_buffer_bytes: 256 * 1024,
        }
    }

    pub fn batch_window(&self) -> Duration {
        self.batch_window
    }

    /// Push raw bytes from the PTY reader. Returns a flushed chunk immediately
    /// if a DEC Mode 2026 frame just closed or if the buffer exceeded safety limits.
    pub fn push(&mut self, chunk: &[u8], now: Instant) -> Option<Vec<u8>> {
        if chunk.is_empty() {
            return None;
        }
        let prev_len = self.buffer.len();
        self.buffer.extend_from_slice(chunk);

        // Scan only the newly appended tail (plus marker overlap) in O(chunk) rather than O(buffer^2).
        let overlap = DEC_SYNC_BEGIN.len().max(DEC_SYNC_END.len());
        let scan_start = prev_len.saturating_sub(overlap);
        let tail = &self.buffer[scan_start..];
        let last_begin = rfind_subsequence(tail, DEC_SYNC_BEGIN);
        let last_end = rfind_subsequence(tail, DEC_SYNC_END);

        match (last_begin, last_end) {
            (Some(b), Some(e)) if b > e => {
                if !self.in_sync_frame {
                    self.in_sync_frame = true;
                    self.sync_started_at = Some(now);
                }
            }
            (Some(_), None) => {
                if !self.in_sync_frame {
                    self.in_sync_frame = true;
                    self.sync_started_at = Some(now);
                }
            }
            (_, Some(_)) => {
                // Synchronized frame closed -> flush atomically right now.
                self.in_sync_frame = false;
                self.sync_started_at = None;
                return Some(self.take_buffer());
            }
            (None, None) => {}
        }

        if self.buffer.len() >= self.max_buffer_bytes {
            self.in_sync_frame = false;
            self.sync_started_at = None;
            return Some(self.take_buffer());
        }

        None
    }

    /// Called on the 6 ms batch timer tick. Holds data if inside an active DEC 2026 frame
    /// unless the safety timeout (`max_sync_hold`) has elapsed.
    pub fn flush_on_tick(&mut self, now: Instant) -> Option<Vec<u8>> {
        if self.buffer.is_empty() {
            return None;
        }
        if self.in_sync_frame {
            if let Some(started) = self.sync_started_at {
                if now.duration_since(started) < self.max_sync_hold {
                    return None;
                }
            }
            // Safety release for an unclosed sync sequence.
            self.in_sync_frame = false;
            self.sync_started_at = None;
        }
        Some(self.take_buffer())
    }

    pub fn flush_all(&mut self) -> Option<Vec<u8>> {
        if self.buffer.is_empty() {
            return None;
        }
        self.in_sync_frame = false;
        self.sync_started_at = None;
        Some(self.take_buffer())
    }

    fn take_buffer(&mut self) -> Vec<u8> {
        let mut out = Vec::with_capacity(16 * 1024);
        std::mem::swap(&mut self.buffer, &mut out);
        out
    }
}

impl Default for PtyOutputCoalescer {
    fn default() -> Self {
        Self::new()
    }
}

fn rfind_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .rposition(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesces_dec_mode_2026_frame_atomically() {
        let mut c = PtyOutputCoalescer::new();
        let t0 = Instant::now();

        assert!(c.push(b"\x1b[?2026hframe-part-1", t0).is_none());
        // Within safety window, tick does not tear the frame
        assert!(c.flush_on_tick(t0 + Duration::from_millis(8)).is_none());

        // Closing the sync frame flushes the entire atomic frame immediately
        let flushed = c
            .push(b"-part-2\x1b[?2026l", t0 + Duration::from_millis(10))
            .expect("should flush on DEC 2026 end");
        assert_eq!(flushed, b"\x1b[?2026hframe-part-1-part-2\x1b[?2026l");
    }

    #[test]
    fn releases_unclosed_sync_frame_after_safety_timeout() {
        let mut c = PtyOutputCoalescer::new();
        let t0 = Instant::now();
        assert!(c.push(b"\x1b[?2026hstuck", t0).is_none());
        let flushed = c
            .flush_on_tick(t0 + Duration::from_millis(60))
            .expect("should release after safety hold");
        assert_eq!(flushed, b"\x1b[?2026hstuck");
    }
}
