import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useRepoStore } from '../repoStore';
import { setLanguage } from '../../lib/i18n';
import { backend } from '../../lib/backend';
import type { AppConfig, GitRepoState, Machine, Repository } from '../../types/domain';

vi.mock('../../lib/backend', () => ({
  backend: {
    getMachines: vi.fn(),
    getConfig: vi.fn(),
    listRepositories: vi.fn(),
    addMachine: vi.fn(),
    removeMachine: vi.fn(),
    discoverRepositories: vi.fn(),
    listGroupBranches: vi.fn(),
  },
}));

function makeRepo(overrides: Partial<Repository> = {}): Repository {
  const state: GitRepoState = {
    currentBranch: 'main',
    isDetachedHead: false,
    headCommitHash: 'abc',
    headCommitMessage: 'Initial',
    isClean: true,
    aheadCount: 0,
    behindCount: 0,
    modifiedFiles: 0,
    untrackedFiles: 0,
    stagedFiles: 0,
    hasConflicts: false,
    operationState: 'idle',
    remotes: [],
  };
  return {
    id: 'repo-1',
    name: 'demo',
    path: '/srv/demo',
    isAccessible: true,
    groupIds: [],
    kind: 'other',
    state,
    ...overrides,
  };
}

function makeMachine(overrides: Partial<Machine> = {}): Machine {
  return {
    id: 'm-1',
    name: 'build-box',
    target: 'example.com',
    connectCommand: null,
    repositories: [{ path: '/srv/shops/shop-a', name: 'shop-a', kind: 'plugin', discoveredAt: 1 }],
    lastState: 'outOfDate',
    lastCheckedAt: 10,
    lastOkAt: null,
    lastReason: 'unreachable',
    createdAt: 1,
    ...overrides,
  };
}

const configWith = (machines: Machine[]): AppConfig => ({
  scanPaths: [],
  groups: [],
  onboarding: {
    completed: true,
    started: true,
    currentStep: 3,
    scanPath: null,
    ownerNames: [],
    groupingStyle: 'topLevel',
    selectedRepoPaths: [],
  },
  machines,
});

describe('machines store slice', () => {
  let store: ReturnType<typeof useRepoStore>;

  beforeEach(() => {
    setActivePinia(createPinia());
    setLanguage('en');
    Object.values(backend).forEach((value) => {
      if (typeof value === 'function' && 'mockReset' in value) {
        (value as { mockReset: () => void }).mockReset();
      }
    });
    store = useRepoStore();
  });

  it('loads machines and merges local with remote rows by key', async () => {
    const machine = makeMachine();
    vi.mocked(backend.getMachines).mockResolvedValue([machine]);
    vi.mocked(backend.listRepositories).mockResolvedValue([
      makeRepo({
        id: 'remote-1',
        name: 'shop-a',
        path: 'build-box:/srv/shops/shop-a',
        machine: 'build-box',
        machineId: 'm-1',
      }),
    ]);
    store.repositories = [makeRepo()];
    store.machines = [machine];

    await store.loadRemoteRepositories();

    expect(store.repositories.map((repo) => repo.path)).toEqual([
      '/srv/demo',
      'build-box:/srv/shops/shop-a',
    ]);
  });

  it('drops remote rows whose machine is no longer configured', async () => {
    vi.mocked(backend.listRepositories).mockResolvedValue([
      makeRepo({
        id: 'remote-1',
        path: 'ghost:/srv/a',
        machine: 'ghost',
        machineId: 'gone',
      }),
    ]);
    store.machines = [];

    await store.loadRemoteRepositories();

    expect(store.repositories).toEqual([]);
  });

  it('keeps an unreachable machine saved as out of date (not a failed add)', async () => {
    const machine = makeMachine({ lastState: 'outOfDate', lastReason: 'unreachable' });
    vi.mocked(backend.addMachine).mockResolvedValue(configWith([machine]));
    vi.mocked(backend.getMachines).mockResolvedValue([machine]);

    const ok = await store.addMachine('build-box', 'example.com', null);

    expect(ok).toBe(true);
    expect(store.machines[0].lastState).toBe('outOfDate');
    expect(store.machines[0].lastReason).toBe('unreachable');
  });

  it('prunes a removed machine\'s rows immediately', async () => {
    const machine = makeMachine();
    store.machines = [machine];
    store.repositories = [
      makeRepo(),
      makeRepo({
        id: 'remote-1',
        path: 'build-box:/srv/shops/shop-a',
        machine: 'build-box',
        machineId: 'm-1',
      }),
    ];
    vi.mocked(backend.removeMachine).mockResolvedValue({
      config: configWith([]),
      report: {
        machineName: 'build-box',
        removedRepositories: 1,
        removedScanPaths: 0,
        affectedGroups: [],
      },
    });

    await store.removeMachine('m-1');

    expect(store.machines).toEqual([]);
    expect(store.repositories.map((repo) => repo.path)).toEqual(['/srv/demo']);
  });

  it('applies a delta to the matching row without duplicating it', () => {
    store.repositories = [
      makeRepo({ path: 'build-box:/srv/a', machine: 'build-box', machineId: 'm-1' }),
    ];
    store.applyReposRefreshed({
      machineId: 'm-1',
      machineName: 'build-box',
      at: 1,
      updates: [
        {
          key: 'build-box:/srv/a',
          isAccessible: false,
          state: { ...makeRepo().state, isClean: false, modifiedFiles: 2 },
          stateToken: 'new-token',
        },
      ],
    });

    expect(store.repositories).toHaveLength(1);
    expect(store.repositories[0].isAccessible).toBe(false);
    expect(store.repositories[0].state.modifiedFiles).toBe(2);
    expect(store.repositories[0].stateToken).toBe('new-token');
  });

  it('merges live machine state into the badge map', () => {
    store.machines = [makeMachine()];
    store.applyMachineState({
      machineId: 'm-1',
      name: 'build-box',
      state: 'needsLogin',
      reason: 'authRequired',
      lastCheckedAt: 20,
      lastOkAt: null,
      nextRetryAt: null,
      checksSlowed: false,
    });

    expect(store.machineStates.get('m-1')?.state).toBe('needsLogin');
    expect(store.machines[0].lastState).toBe('needsLogin');
  });
});
