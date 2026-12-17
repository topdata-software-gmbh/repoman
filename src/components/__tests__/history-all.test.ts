import { flushPromises, mount } from '@vue/test-utils';
import { nextTick } from 'vue';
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

function source(key: string): HistorySource {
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

function repository(path: string, head = 'a'.repeat(40)): Repository {
  const value = source(path);
  return {
    id: path,
    name: value.name,
    path,
    isAccessible: true,
    state: {
      currentBranch: 'main',
      isDetachedHead: false,
      headCommitHash: head,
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

function historyEntry(
  repoKey: string,
  hash: string,
  timestamp: number,
  message?: string,
): HistoryEntry {
  const value = source(repoKey);
  return {
    repoKey,
    repoName: value.name,
    machine: value.machine,
    hash,
    shortHash: hash.slice(0, 7),
    message: message ?? `Save ${hash.slice(0, 4)}`,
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

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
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

function buttonByText(text: string): HTMLButtonElement | undefined {
  return Array.from(document.querySelectorAll('button')).find(
    (button) => button.textContent?.trim() === text,
  );
}

function mountWorkspace() {
  const wrapper = mount(HistoryWorkspace, { attachTo: document.body });
  activeWrappers.push(wrapper);
  return wrapper;
}

function mountSidebarAndWorkspace() {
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
  const repoStore = useRepoStore();
  repoStore.repositories = [repository('/srv/a')];
  repoStore.config.groups = [];
  repoStore.selectedGroupId = 'some-group';
});

afterEach(() => {
  for (const wrapper of activeWrappers) wrapper.unmount();
  activeWrappers = [];
  document.body.innerHTML = '';
});

describe('History all-repositories scope', () => {
  it('opens all scope from the sidebar top-level entry without changing selectedGroupId', async () => {
    const repoStore = useRepoStore();
    const historyStore = useHistoryStore();
    const a = source('/srv/a');
    queryHistory.mockResolvedValue({
      entries: [historyEntry(a.key, '1'.repeat(40), 1_700_000_000)],
      hasMore: false,
      cursors: [],
      sources: [okStatus(a)],
    });
    mountSidebarAndWorkspace();

    const navButtons = Array.from(document.querySelectorAll('button')).filter(
      (button) => button.textContent?.trim() === 'History',
    );
    expect(navButtons.length).toBeGreaterThan(0);
    const topLevel = navButtons[0];
    topLevel.click();
    await flushPromises();

    expect(historyStore.open).toBe(true);
    expect(historyStore.scope).toEqual({ kind: 'all' });
    expect(historyStore.groupFilterIds).toEqual([]);
    expect(repoStore.selectedGroupId).toBe('some-group');
    expect(queryHistory).toHaveBeenCalledWith(
      expect.objectContaining({
        scope: { kind: 'all' },
        groupFilterIds: [],
        continuation: null,
      }),
    );
    expect(bodyText()).toContain('All projects');
    expect(bodyText()).toContain('Save 1111');
  });

  it('toggles group filter chips with aria-pressed, supports multi-select, and clears filters', async () => {
    const repoStore = useRepoStore();
    const historyStore = useHistoryStore();
    repoStore.config.groups = [
      group('g1', 'Shops', ['/srv/a']),
      group('g2', 'Products', ['/srv/a']),
    ];
    const a = source('/srv/a');
    queryHistory.mockResolvedValue({
      entries: [historyEntry(a.key, '1'.repeat(40), 1_700_000_000)],
      hasMore: false,
      cursors: [],
      sources: [okStatus(a)],
    });
    mountWorkspace();
    await historyStore.openAllScope();
    await flushPromises();

    const shopsChip = buttonByLabel('Filter by Shops');
    const productsChip = buttonByLabel('Filter by Products');
    expect(shopsChip).toBeDefined();
    expect(productsChip).toBeDefined();
    expect(shopsChip?.getAttribute('aria-pressed')).toBe('false');
    expect(buttonByText('Clear filters')).toBeUndefined();

    shopsChip?.click();
    await flushPromises();
    expect(historyStore.groupFilterIds).toEqual(['g1']);
    expect(buttonByLabel('Filter by Shops')?.getAttribute('aria-pressed')).toBe('true');
    expect(queryHistory).toHaveBeenLastCalledWith(
      expect.objectContaining({ groupFilterIds: ['g1'] }),
    );

    buttonByLabel('Filter by Products')?.click();
    await flushPromises();
    expect(historyStore.groupFilterIds).toEqual(['g1', 'g2']);
    expect(buttonByLabel('Filter by Products')?.getAttribute('aria-pressed')).toBe('true');
    expect(buttonByText('Clear filters')).toBeDefined();

    buttonByText('Clear filters')?.click();
    await flushPromises();
    expect(historyStore.groupFilterIds).toEqual([]);
    expect(buttonByLabel('Filter by Shops')?.getAttribute('aria-pressed')).toBe('false');
    expect(buttonByLabel('Filter by Products')?.getAttribute('aria-pressed')).toBe('false');
    expect(buttonByText('Clear filters')).toBeUndefined();
    expect(queryHistory).toHaveBeenLastCalledWith(
      expect.objectContaining({ groupFilterIds: [] }),
    );
  });

  it('loads more pages with a loading-more status and shows the end-of-list state', async () => {
    const historyStore = useHistoryStore();
    const a = source('/srv/a');
    const first = historyEntry(a.key, '1'.repeat(40), 1_700_000_000, 'First save');
    const second = historyEntry(a.key, '2'.repeat(40), 1_700_000_000 - 60, 'Older save');
    queryHistory.mockResolvedValueOnce({
      entries: [first],
      hasMore: true,
      cursors: [
        {
          source: a,
          cursor: { anchor: 'a'.repeat(40), lastTimestamp: first.timestamp, lastHash: first.hash },
        },
      ],
      sources: [okStatus(a)],
    });
    mountWorkspace();
    await historyStore.openAllScope();
    await flushPromises();

    const loadMore = buttonByText('Load more');
    expect(loadMore).toBeDefined();
    expect(bodyText()).toContain('First save');

    const deferredPage = deferred<HistoryPage>();
    queryHistory.mockReturnValueOnce(deferredPage.promise);
    loadMore?.click();
    await nextTick();
    await flushPromises();
    expect(historyStore.loadingMore).toBe(true);
    expect(bodyText()).toContain('Loading older saves…');
    expect(document.querySelector('[aria-busy="true"]')).not.toBeNull();

    deferredPage.resolve({
      entries: [second],
      hasMore: false,
      cursors: [
        {
          source: a,
          cursor: { anchor: 'a'.repeat(40), lastTimestamp: second.timestamp, lastHash: second.hash },
        },
      ],
      sources: [okStatus(a)],
    });
    await flushPromises();

    expect(historyStore.loadingMore).toBe(false);
    expect(bodyText()).toContain('Older save');
    expect(bodyText()).toContain('No older saves to show.');
    expect(buttonByText('Load more')).toBeUndefined();
  });

  it('shows a quiet stale notice with Refresh and changes rows only on explicit refresh', async () => {
    const historyStore = useHistoryStore();
    const a = source('/srv/a');
    const oldEntry = historyEntry(a.key, '1'.repeat(40), 1_700_000_000, 'Old commit');
    const newEntry = historyEntry(a.key, '2'.repeat(40), 1_700_000_060, 'Fresh commit');
    queryHistory.mockResolvedValueOnce({
      entries: [oldEntry],
      hasMore: false,
      cursors: [
        {
          source: a,
          cursor: { anchor: 'a'.repeat(40), lastTimestamp: oldEntry.timestamp, lastHash: oldEntry.hash },
        },
      ],
      sources: [okStatus(a)],
    });
    mountWorkspace();
    await historyStore.openAllScope();
    await flushPromises();

    historyStore.markStaleIfHeadChanged(a.key, 'b'.repeat(40));
    await flushPromises();
    expect(historyStore.stale).toBe(true);
    expect(bodyText()).toContain('New saves available');
    expect(bodyText()).toContain('Old commit');
    expect(bodyText()).not.toContain('Fresh commit');
    expect(historyStore.entries).toHaveLength(1);

    queryHistory.mockResolvedValueOnce({
      entries: [newEntry, oldEntry],
      hasMore: false,
      cursors: [
        {
          source: a,
          cursor: { anchor: 'b'.repeat(40), lastTimestamp: oldEntry.timestamp, lastHash: oldEntry.hash },
        },
      ],
      sources: [okStatus(a)],
    });
    buttonByText('Refresh')?.click();
    await flushPromises();
    expect(historyStore.stale).toBe(false);
    expect(bodyText()).not.toContain('New saves available');
    expect(bodyText()).toContain('Fresh commit');
    expect(historyStore.selectedEntryKey).toBe(oldEntry.repoKey + '\0' + oldEntry.hash);
  });

  it('shows the history-changed notice after refresh removes an entry', async () => {
    const historyStore = useHistoryStore();
    const a = source('/srv/a');
    const oldEntry = historyEntry(a.key, '1'.repeat(40), 1_700_000_000, 'Old commit');
    const newEntry = historyEntry(a.key, '2'.repeat(40), 1_700_000_060, 'Fresh commit');
    queryHistory.mockResolvedValueOnce({
      entries: [oldEntry],
      hasMore: false,
      cursors: [],
      sources: [okStatus(a)],
    });
    mountWorkspace();
    await historyStore.openAllScope();
    await flushPromises();
    queryHistory.mockResolvedValueOnce({
      entries: [newEntry],
      hasMore: false,
      cursors: [],
      sources: [okStatus(a)],
    });
    await historyStore.refresh();
    await flushPromises();

    expect(historyStore.historyChanged).toBe(true);
    expect(bodyText()).toContain('History changed');
    expect(bodyText()).toContain('Some saves are no longer available');
    expect(bodyText()).toContain('Fresh commit');
    expect(bodyText()).not.toContain('Old commit');
  });

  it('shows every empty state with its next action', async () => {
    const repoStore = useRepoStore();
    const historyStore = useHistoryStore();
    repoStore.repositories = [];
    repoStore.config.groups = [group('g1', 'Shops', ['/srv/a'])];
    queryHistory.mockResolvedValue({
      entries: [],
      hasMore: false,
      cursors: [],
      sources: [],
    });
    mountWorkspace();
    await historyStore.openAllScope();
    await flushPromises();
    expect(bodyText()).toContain('No projects found');
    const addFolder = buttonByText('Add folder');
    expect(addFolder).toBeDefined();
    addFolder?.click();
    expect(repoStore.scanModalOpen).toBe(true);

    // A filter group with a workspace repository but no results shows the filtered empty state.
    repoStore.repositories = [repository('/srv/a')];
    queryHistory.mockResolvedValue({
      entries: [],
      hasMore: false,
      cursors: [],
      sources: [],
    });
    await historyStore.openAllScope();
    await flushPromises();
    await historyStore.toggleGroupFilter('g1');
    await flushPromises();
    expect(bodyText()).toContain('No projects match the selected groups');
    const clear = buttonByText('Clear filters');
    expect(clear).toBeDefined();
    clear?.click();
    await flushPromises();
    expect(historyStore.groupFilterIds).toEqual([]);
  });

  it('shows list errors with retry/close actions and shows a partial-unavailable notice', async () => {
    const historyStore = useHistoryStore();
    const a = source('/srv/a');
    const remote = source('build-box:/srv/b');
    queryHistory.mockRejectedValueOnce(new Error('not-a-repository'));
    mountWorkspace();
    await historyStore.openAllScope();
    await flushPromises();

    expect(historyStore.listError).toContain('not-a-repository');
    expect(bodyText()).toContain('This folder is no longer a Git project.');
    expect(buttonByText('Try again')).toBeDefined();
    expect(buttonByText('Close')).toBeDefined();

    queryHistory.mockResolvedValueOnce({
      entries: [historyEntry(a.key, '1'.repeat(40), 1_700_000_000, 'Available save')],
      hasMore: false,
      cursors: [],
      sources: [okStatus(a), unavailableStatus(remote, 'machine-timeout')],
    });
    buttonByText('Try again')?.click();
    await flushPromises();
    expect(historyStore.listError).toBeNull();
    expect(bodyText()).toContain('Available save');
    expect(bodyText()).toContain('Some projects could not be read');
    expect(bodyText()).toContain('b');
    expect(bodyText()).toContain('Refresh');

    queryHistory.mockRejectedValueOnce(new Error('not-a-repository'));
    await historyStore.refresh();
    await flushPromises();
    expect(bodyText()).toContain('This folder is no longer a Git project.');
    const close = buttonByText('Close');
    expect(close).toBeDefined();
    close?.click();
    await flushPromises();
    expect(historyStore.open).toBe(false);
    expect(document.querySelector('[role="dialog"]')).toBeNull();
  });
});
