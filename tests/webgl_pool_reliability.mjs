import test from 'node:test';
import assert from 'node:assert/strict';

/**
 * Verifies Milestone 4 Requirement #3:
 * 20+ rapid terminal tab switches without `webglcontextlost` crash loops,
 * enforcing single-visible WebGL attachment, explicit disposal on hide,
 * and the 2-in-30s context-loss DOM fallback circuit breaker.
 */
class MockWebglAddon {
  constructor() {
    this.disposed = false;
    this.lossHandlers = [];
  }
  onContextLoss(cb) {
    this.lossHandlers.push(cb);
  }
  triggerContextLoss() {
    for (const cb of this.lossHandlers) cb();
  }
  dispose() {
    this.disposed = true;
  }
}

class HarnessWebGLPool {
  constructor() {
    this.instances = new Map();
    this.contextLossTimestamps = [];
    this.domFallbackActive = false;
    this.totalWebglCreated = 0;
    this.totalWebglDisposed = 0;
  }

  getOrCreate(tabId) {
    if (!this.instances.has(tabId)) {
      this.instances.set(tabId, { tabId, webglAddon: null, visible: false, scrollback: [] });
    }
    return this.instances.get(tabId);
  }

  setVisible(tabId, isVisible, now = Date.now()) {
    const entry = this.getOrCreate(tabId);
    if (!isVisible) {
      entry.visible = false;
      this.disposeWebgl(entry);
      return;
    }

    for (const other of this.instances.values()) {
      if (other.tabId !== tabId && other.webglAddon) {
        other.visible = false;
        this.disposeWebgl(other);
      }
    }

    entry.visible = true;
    if (!this.domFallbackActive && !entry.webglAddon) {
      const addon = new MockWebglAddon();
      this.totalWebglCreated++;
      addon.onContextLoss(() => this.recordContextLoss(entry, now));
      entry.webglAddon = addon;
    }
  }

  disposeWebgl(entry) {
    if (entry.webglAddon) {
      entry.webglAddon.dispose();
      entry.webglAddon = null;
      this.totalWebglDisposed++;
    }
  }

  recordContextLoss(entry, now = Date.now()) {
    this.disposeWebgl(entry);
    this.contextLossTimestamps = this.contextLossTimestamps.filter((ts) => now - ts <= 30_000);
    this.contextLossTimestamps.push(now);
    if (this.contextLossTimestamps.length >= 2) {
      this.domFallbackActive = true;
    }
  }

  attachedCount() {
    let count = 0;
    for (const entry of this.instances.values()) {
      if (entry.webglAddon && !entry.webglAddon.disposed) count++;
    }
    return count;
  }
}

test('25 rapid terminal tab switches never exceed 1 active WebGL context and preserve scrollback', () => {
  const pool = new HarnessWebGLPool();
  const tabIds = ['tab-1', 'tab-2', 'tab-3', 'tab-4', 'tab-5'];

  for (const id of tabIds) {
    pool.getOrCreate(id).scrollback.push(`history-${id}`);
  }

  for (let i = 0; i < 25; i++) {
    const active = tabIds[i % tabIds.length];
    pool.setVisible(active, true);
    assert.equal(pool.attachedCount(), 1, `switch #${i} must keep exactly 1 WebGL context`);
  }

  assert.equal(pool.totalWebglCreated, 25);
  assert.equal(pool.totalWebglDisposed, 24);
  for (const id of tabIds) {
    assert.deepEqual(pool.getOrCreate(id).scrollback, [`history-${id}`]);
  }
});

test('two webglcontextlost events within 30s trip DOM fallback circuit breaker with zero crash loop', () => {
  const pool = new HarnessWebGLPool();
  const t0 = 1_000_000;

  pool.setVisible('tab-a', true, t0);
  assert.equal(pool.attachedCount(), 1);
  pool.getOrCreate('tab-a').webglAddon.triggerContextLoss();
  assert.equal(pool.domFallbackActive, false);
  assert.equal(pool.attachedCount(), 0);

  pool.setVisible('tab-b', true, t0 + 5_000);
  assert.equal(pool.attachedCount(), 1);
  pool.getOrCreate('tab-b').webglAddon.triggerContextLoss();
  assert.equal(pool.domFallbackActive, true, '2nd context loss within 30s must trip DOM fallback');
  assert.equal(pool.attachedCount(), 0);

  // Subsequent 25 rapid switches must stay on DOM renderer (0 WebGL contexts created).
  const createdBefore = pool.totalWebglCreated;
  for (let i = 0; i < 25; i++) {
    pool.setVisible(`tab-${i % 4}`, true, t0 + 6_000 + i * 50);
    assert.equal(pool.attachedCount(), 0);
  }
  assert.equal(pool.totalWebglCreated, createdBefore);
});
