import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import HistoryWorkspace from '../HistoryWorkspace.vue';
import Sidebar from '../Sidebar.vue';
import { useHistoryStore } from '../../stores/historyStore';
import { useRepoStore } from '../../stores/repoStore';
import { setLanguage } from '../../lib/i18n';
import type {
  DiffFileEntry,
  FilePreview,
  HistoryEntry,
  HistoryPage,
  HistorySource,
  HistorySourceStatus,
  ProjectComparison,
  RepoGroup,
  Repository,
} from '../../types/domain';

const { queryHistory, reviewProject, reviewFile } = vi.hoisted(() => ({
  queryHistory: vi.fn(),
  reviewProject: vi.fn(),
  reviewFile: vi.fn(),
}));

vi.mock('../../lib/backend', () => ({
  backend: { queryHistory, reviewProject, reviewFile },
  isTauri: false,
  backendMode: 'web',
}));

function source(key: string, overrides: Partial<HistorySource> = {}): HistorySource {
  const colon = key.indexOf(':');
  const machine = colon >= 0 ? key.slice(0, colon) : null;
  const path = colon >= 0 ? key.slice(colon + 1) : key;
  const segments = path.split('/').filter(Boolean);
  return {
    key,
    name: segments[segments.length - 1] ?? path,
    parentName: segments.length >= 2 ? segments[segments.length - 2] : null,
    path,
    machine,
    ...overrides,
  };
}

function okStatus(value: HistorySource): HistorySourceStatus {
  return { source: value, state: 'ok', errorCode: null };
}

function unavailableStatus(
  value: HistorySource,
  code = 'machine-unreachable',
): HistorySourceStatus {
  return { source: value, state: 'unavailable', errorCode: code };
}

function group(id: string, name: string, repoPaths: string[]): RepoGroup {
  return {
    id,
    name,
    color: '#000000',
    repoPaths,
    settings: {
      syncBranching: true,
      autoStashOnSwitch: true,
      defaultBaseBranch: 'main',
    },
  };
}

function repository(path: string, name: string): Repository {
  const value = source(path);
  return {
    id: path,
    name,
    path,
    isAccessible: true,
    state: {
      currentBranch: 'main',
      isDetachedHead: false,
      headCommitHash: 'a'.repeat(40),
      headCommitMessage: 'head',
      isClean: true,
      aheadCount: 0,
      behindCount: 0,
      modifiedFiles: 0,
      untrackedFiles: 0,
      stagedFiles: 0,
      hasConflicts: false,
      operationState: 'idle',
      remotes: [],
    },
    groupIds: ['g1'],
    kind: 'other',
    machine: value.machine,
    machineId: null,
    stateToken: 'token',
  };
}

function historyEntry(repoKey: string, hash: string, timestamp: number): HistoryEntry {
  const value = source(repoKey);
  return {
    repoKey,
    repoName: value.name,
    machine: value.machine,
    hash,
    shortHash: hash.slice(0, 7),
    message: `Save ${hash.slice(0, 4)}`,
    author: 'Author',
    timestamp,
    isMerge: false,
    isRoot: false,
  };
}

function fileEntry(path: string): DiffFileEntry {
  return {
    path,
    oldPath: null,
    status: 'modified',
    kind: 'text',
    whitespaceOnly: false,
    addedLines: 1,
    removedLines: 1,
  };
}

function previewFor(path: string): FilePreview {
  return {
    path,
    oldPath: null,
    status: 'modified',
    kind: 'text',
    whitespaceOnly: false,
    addedLines: 1,
    removedLines: 1,
    notice: null,
    text: {
      rows: [],
      truncated: false,
      truncationReason: null,
      raw: '',
      language: 'plaintext',
    },
  };
}

let activeWrappers: Array<{ unmount: () => void }> = [];

function bodyText(): string {
  return document.body.textContent ?? '';
}

function buttonByLabel(label: string): HTMLButtonElement | undefined {
  return Array.from(document.querySelectorAll('button')).find(
    (button) => button.getAttribute('aria-label') === label,
  );
}

function mountWorkspaceAndSidebar() {
  const sidebar = mount(Sidebar, { attachTo: document.body });
  const workspace = mount(HistoryWorkspace, { attachTo: document.body });
  activeWrappers.push(sidebar, workspace);
  return { sidebar, workspace };
}

beforeEach(() => {
  setActivePinia(createPinia());
  setLanguage('en');
  queryHistory.mockReset();
  reviewProject.mockReset();
  reviewFile.mockReset();
  reviewProject.mockImplementation(async (request: { path: string }) => {
    const comparison: ProjectComparison = {
      path: request.path,
      name: request.path.split('/').pop() ?? request.path,
      mode: 'save',
      state: 'ready',
      files: [fileEntry('a.ts')],
      summary: { fileCount: 1, addedLines: 1, removedLines: 1 },
      saved: null,
      error: null,
    };
    return comparison;
  });
  reviewFile.mockImplementation(async (request: { filePath: string }) =>
    previewFor(request.filePath),
  );
  document.body.innerHTML = '';
  activeWrappers = [];
});

afterEach(() => {
  for (const wrapper of activeWrappers) wrapper.unmount();
  activeWrappers = [];
  document.body.innerHTML = '';
});

describe('History group scope entry point and presentation', () => {
  it('opens group scope from the sidebar action without changing selectedGroupId', async () => {
    const repoStore = useRepoStore();
    const historyStore = useHistoryStore();
    const paths = [
      '/srv/a',
      '/srv/one/shop',
      'build-box:/srv/two/shop',
      '/srv/unique',
    ];
    repoStore.config.groups = [group('g1', 'Shops', paths)];
    repoStore.repositories = paths.map((path) =>
      repository(path, source(path).name),
    );
    repoStore.selectedGroupId = 'all';

    const a = source('/srv/a');
    const shopOne = source('/srv/one/shop');
    const shopTwo = source('build-box:/srv/two/shop');
    const unique = source('/srv/unique');
    const entries = [
      historyEntry(unique.key, '1'.repeat(40), 1_700_000_100),
      historyEntry(shopTwo.key, '2'.repeat(40), 1_700_000_090),
      historyEntry(shopOne.key, '3'.repeat(40), 1_700_000_080),
      historyEntry(a.key, '4'.repeat(40), 1_700_000_070),
    ];
    const response: HistoryPage = {
      entries,
      hasMore: false,
      cursors: [],
      sources: [
        okStatus(a),
        okStatus(unique),
        okStatus(shopOne),
        okStatus(shopTwo),
      ],
    };
    queryHistory.mockResolvedValue(response);

    mountWorkspaceAndSidebar();
    const action = buttonByLabel('Open history for group Shops');
    expect(action).toBeDefined();
    expect(action?.className).toContain('focus-within:opacity-100');
    expect(action?.className).toContain('group-hover:opacity-100');
    action?.click();
    await flushPromises();

    expect(historyStore.scope).toEqual({ kind: 'group', groupId: 'g1' });
    expect(historyStore.originRepoKey).toBeNull();
    expect(repoStore.selectedGroupId).toBe('all');
    expect(queryHistory).toHaveBeenCalledWith(
      expect.objectContaining({ scope: { kind: 'group', groupId: 'g1' } }),
    );

    expect(bodyText()).toContain('Group Shops');
    const grid = document.querySelector('[role="grid"]');
    expect(grid?.textContent).toContain('Project');
    const rows = document.querySelectorAll<HTMLElement>('[role="grid"] tbody tr');
    expect(rows).toHaveLength(4);
    const rowText = rows[0].textContent ?? '';
    expect(rowText).toContain('unique');
    const collisionRows = Array.from(rows).map((row) => row.textContent ?? '');
    expect(collisionRows.some((text) => text.includes('shop · one'))).toBe(true);
    expect(collisionRows.some((text) => text.includes('shop · two'))).toBe(true);
    const remoteRow = Array.from(rows).find((row) =>
      (row.textContent ?? '').includes('Save 2222'),
    );
    expect(remoteRow?.textContent).toContain('build-box');
    const localRow = Array.from(rows).find((row) =>
      (row.textContent ?? '').includes('Save 3333'),
    );
    expect(localRow?.textContent).not.toContain('build-box');
    // Full path stays in tooltip/accessible description, not visible row text.
    expect(bodyText()).not.toContain('/srv/two/shop');
    const tooltipElement = Array.from(document.querySelectorAll('[title]')).find((element) =>
      (element.getAttribute('title') ?? '').includes('/srv/two/shop'),
    );
    expect(tooltipElement).toBeDefined();
    expect(tooltipElement?.getAttribute('title')).toContain('build-box');
  });

  it('shows a group-empty state naming the next action for an empty group', async () => {
    const repoStore = useRepoStore();
    const historyStore = useHistoryStore();
    repoStore.config.groups = [group('empty-group', 'EmptyGroup', [])];
    repoStore.repositories = [repository('/srv/alpha', 'alpha')];
    queryHistory.mockResolvedValue({
      entries: [],
      hasMore: false,
      cursors: [],
      sources: [],
    });

    mountWorkspaceAndSidebar();
    buttonByLabel('Open history for group EmptyGroup')?.click();
    await flushPromises();
    expect(historyStore.open).toBe(true);
    expect(bodyText()).toContain('No projects in this group');
    expect(bodyText()).toContain('EmptyGroup');
    const addFolder = Array.from(document.querySelectorAll('button')).find(
      (button) => button.textContent?.trim() === 'Add folder',
    );
    expect(addFolder).toBeDefined();
  });

  it('shows one partial-unavailable notice naming the unavailable member while keeping entries', async () => {
    const repoStore = useRepoStore();
    const historyStore = useHistoryStore();
    repoStore.config.groups = [
      group('g1', 'Shops', ['/srv/a', 'build-box:/srv/b']),
    ];
    repoStore.repositories = [
      repository('/srv/a', 'a'),
      repository('build-box:/srv/b', 'b'),
    ];
    const a = source('/srv/a');
    const remote = source('build-box:/srv/b');
    queryHistory.mockResolvedValue({
      entries: [historyEntry(a.key, '1'.repeat(40), 1_700_000_000)],
      hasMore: false,
      cursors: [],
      sources: [okStatus(a), unavailableStatus(remote, 'machine-unreachable')],
    });

    mountWorkspaceAndSidebar();
    buttonByLabel('Open history for group Shops')?.click();
    await flushPromises();
    expect(historyStore.open).toBe(true);
    expect(bodyText()).toContain('Some projects could not be read');
    expect(bodyText()).toContain('b');
    expect(bodyText()).toContain('Save 1111');
    const notice = Array.from(document.querySelectorAll('[role="status"]')).find((element) =>
      (element.textContent ?? '').includes('Some projects could not be read'),
    );
    expect(notice?.textContent).toContain('Refresh');
  });
});
