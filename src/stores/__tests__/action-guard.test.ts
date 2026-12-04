import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useRepoStore } from '../repoStore';
import { setLanguage } from '../../lib/i18n';
import { backend } from '../../lib/backend';
import type { GitRepoState, Repository } from '../../types/domain';

vi.mock('../../lib/backend', () => ({
  backend: {
    executeGroupAction: vi.fn(),
    refreshRepository: vi.fn(),
    listGroupBranches: vi.fn(),
  },
}));

function makeRepo(path: string, stateToken: string): Repository {
  const state: GitRepoState = {
    currentBranch: 'main',
    isDetachedHead: false,
    headCommitHash: 'abc',
    headCommitMessage: 'Initial',
    isClean: false,
    aheadCount: 0,
    behindCount: 0,
    modifiedFiles: 1,
    untrackedFiles: 0,
    stagedFiles: 0,
    hasConflicts: false,
    operationState: 'idle',
    remotes: [],
  };
  return {
    id: path,
    name: path.split('/').pop() ?? path,
    path,
    isAccessible: true,
    groupIds: [],
    kind: 'other',
    state,
    stateToken,
  };
}

describe('guarded group actions', () => {
  let store: ReturnType<typeof useRepoStore>;

  beforeEach(() => {
    setActivePinia(createPinia());
    setLanguage('en');
    vi.mocked(backend.executeGroupAction).mockReset();
    vi.mocked(backend.refreshRepository).mockReset();
    vi.mocked(backend.listGroupBranches).mockReset().mockResolvedValue([]);
    store = useRepoStore();
  });

  it('sends the displayed state token for every member', async () => {
    const a = makeRepo('/srv/a', 'token-a');
    const b = makeRepo('build-box:/srv/b', 'token-b');
    store.repositories = [a, b];
    vi.mocked(backend.executeGroupAction).mockResolvedValue({ results: [], refused: [] });
    vi.mocked(backend.refreshRepository).mockImplementation(async (path) =>
      path === b.path ? b : a,
    );

    await store.executeGroupAction('pull');

    expect(backend.executeGroupAction).toHaveBeenCalledWith(
      ['/srv/a', 'build-box:/srv/b'],
      'pull',
      5,
      [
        { repoKey: '/srv/a', stateToken: 'token-a' },
        { repoKey: 'build-box:/srv/b', stateToken: 'token-b' },
      ],
    );
  });

  it('surfaces an all-or-nothing refusal with the changed names', async () => {
    const a = makeRepo('/srv/a', 'token-a');
    const b = makeRepo('/srv/b', 'token-b');
    store.repositories = [a, b];
    vi.mocked(backend.executeGroupAction).mockResolvedValue({
      results: [],
      refused: [{ repoPath: '/srv/b', reason: 'action-refused-stale' }],
    });
    vi.mocked(backend.refreshRepository).mockImplementation(async (path) =>
      path === b.path ? b : a,
    );

    await store.executeGroupAction('pull');

    expect(store.toasts).toHaveLength(1);
    expect(store.toasts[0].kind).toBe('error');
    expect(store.toasts[0].title).toContain('changed in the meantime');
    expect(store.toasts[0].title).toContain('b');
  });

  it('never reports an unknown outcome as success', async () => {
    const a = makeRepo('/srv/a', 'token-a');
    store.repositories = [a];
    vi.mocked(backend.executeGroupAction).mockResolvedValue({
      results: [
        {
          repoPath: '/srv/a',
          success: false,
          output: '',
          error: null,
          runId: null,
          commitHash: null,
          outcome: 'unknown',
          errorCode: 'action-outcome-unknown',
        },
      ],
      refused: [],
    });
    vi.mocked(backend.refreshRepository).mockResolvedValue(a);

    await store.executeGroupAction('pull');

    expect(store.toasts.some((toast) => toast.title.includes('out of date'))).toBe(true);
    expect(store.toasts.some((toast) => toast.kind === 'success')).toBe(false);
  });
});
