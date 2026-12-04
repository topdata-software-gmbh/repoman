import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useRepoStore } from '../repoStore';
import { backend } from '../../lib/backend';

vi.mock('../../lib/backend', () => ({
  backend: {
    setVisibility: vi.fn().mockResolvedValue(undefined),
  },
}));

describe('visibility reporting', () => {
  let store: ReturnType<typeof useRepoStore>;

  beforeEach(() => {
    vi.useFakeTimers();
    setActivePinia(createPinia());
    vi.mocked(backend.setVisibility).mockClear();
    store = useRepoStore();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('debounces visible key reports by 300 ms', async () => {
    store.setVisibleKeys(['/a']);
    store.setVisibleKeys(['/a', '/b']);

    await vi.advanceTimersByTimeAsync(299);
    expect(backend.setVisibility).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(1);
    expect(backend.setVisibility).toHaveBeenCalledTimes(1);
    expect(backend.setVisibility).toHaveBeenCalledWith(
      expect.objectContaining({
        appVisible: expect.any(Boolean),
        visibleRepoKeys: ['/a', '/b'],
      }),
    );
  });

  it('sends openRepoKey with the visible set', async () => {
    store.setOpenRepoKey('build-box:/srv/b');
    await vi.advanceTimersByTimeAsync(300);

    expect(backend.setVisibility).toHaveBeenCalledWith(
      expect.objectContaining({ openRepoKey: 'build-box:/srv/b' }),
    );
  });

  it('stops counting as visible when the app is hidden', async () => {
    store.setAppVisible(false);

    expect(store.appVisible).toBe(false);
    expect(backend.setVisibility).toHaveBeenCalledWith(
      expect.objectContaining({ appVisible: false }),
    );
  });
});
