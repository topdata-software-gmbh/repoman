import { afterEach, describe, expect, it, vi } from 'vitest';

class FakeEventSource {
  static instances: FakeEventSource[] = [];
  listeners = new Map<string, (event: Event) => void>();
  closed = false;
  constructor(public url: URL | string) {
    FakeEventSource.instances.push(this);
  }
  addEventListener(name: string, handler: EventListener): void {
    this.listeners.set(name, handler as (event: Event) => void);
  }
  close(): void {
    this.closed = true;
  }
  emit(name: string, payload: unknown): void {
    this.listeners.get(name)?.({ data: JSON.stringify(payload) } as MessageEvent);
  }
}

describe('event mapping (specs/006, contract C1)', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    FakeEventSource.instances = [];
  });

  it('maps repos-refreshed and machine-state to the handlers', async () => {
    vi.stubGlobal('EventSource', FakeEventSource);
    const { subscribeToEvents } = await import('../backend');
    const onReposRefreshed = vi.fn();
    const onMachineState = vi.fn();

    const unsubscribe = await subscribeToEvents({ onReposRefreshed, onMachineState });
    const source = FakeEventSource.instances[FakeEventSource.instances.length - 1];

    source.emit('repos-refreshed', {
      machineId: 'm-1',
      machineName: 'build-box',
      at: 1,
      updates: [
        { key: 'build-box:/srv/a', isAccessible: true, state: {}, stateToken: 't' },
      ],
    });
    source.emit('machine-state', {
      machineId: 'm-1',
      name: 'build-box',
      state: 'upToDate',
      reason: null,
      lastCheckedAt: 1,
      lastOkAt: 1,
      nextRetryAt: null,
      checksSlowed: false,
    });

    expect(onReposRefreshed).toHaveBeenCalledTimes(1);
    expect(onReposRefreshed.mock.calls[0][0].updates[0].key).toBe('build-box:/srv/a');
    expect(onMachineState).toHaveBeenCalledTimes(1);
    expect(onMachineState.mock.calls[0][0].state).toBe('upToDate');

    unsubscribe();
    expect(source.closed).toBe(true);
  });

  it('ignores a malformed frame instead of breaking the live view', async () => {
    vi.stubGlobal('EventSource', FakeEventSource);
    const { subscribeToEvents } = await import('../backend');
    const onReposRefreshed = vi.fn();

    await subscribeToEvents({ onReposRefreshed });
    const source = FakeEventSource.instances[FakeEventSource.instances.length - 1];
    source.listeners.get('repos-refreshed')?.({
      data: '{not json',
    } as MessageEvent);

    expect(onReposRefreshed).not.toHaveBeenCalled();
  });
});
