import { flushPromises } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useHistoryStore } from '../historyStore';
import { useRepoStore } from '../repoStore';
import { setLanguage } from '../../lib/i18n';
import type {
  DiffFileEntry,
  FilePreview,
  HistoryEntry,
  HistoryPage,
  HistorySource,
  HistorySourceCursor,
  HistorySourceStatus,
  ProjectComparison,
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

function okStatus(sourceValue: HistorySource): HistorySourceStatus {
  return { source: sourceValue, state: 'ok', errorCode: null };
}

function errorStatus(
  sourceValue: HistorySource,
  code = 'machine-unreachable',
): HistorySourceStatus {
  return { source: sourceValue, state: 'unavailable', errorCode: code };
}

function entry(
  repoKey: string,
  hash: string,
  timestamp: number,
  overrides: Partial<HistoryEntry> = {},
): HistoryEntry {
  return {
    repoKey,
    repoName: source(repoKey).name,
    machine: source(repoKey).machine,
    hash,
    shortHash: hash.slice(0, 7),
    message: `message ${hash.slice(0, 4)}`,
    author: 'Author',
    timestamp,
    isMerge: false,
    isRoot: false,
    ...overrides,
  };
}

function sourceCursor(
  sourceValue: HistorySource,
  anchor: string,
  lastTimestamp: number | null = null,
  lastHash: string | null = null,
): HistorySourceCursor {
  return {
    source: sourceValue,
    cursor: { anchor, lastTimestamp, lastHash },
  };
}

function page(
  entries: HistoryEntry[],
  overrides: Partial<HistoryPage> = {},
): HistoryPage {
  return {
    entries,
    hasMore: false,
    cursors: [],
    sources: [],
    ...overrides,
  };
}

function fileEntry(path = 'file.ts'): DiffFileEntry {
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

function comparison(path: string, files: DiffFileEntry[] = [fileEntry()]): ProjectComparison {
  return {
    path,
    name: path.split('/').pop() ?? path,
    mode: 'save',
    state: files.length > 0 ? 'ready' : 'empty',
    files,
    summary: {
      fileCount: files.length,
      addedLines: files.length,
      removedLines: files.length,
    },
    saved: null,
    error: null,
  };
}

function preview(path = 'file.ts'): FilePreview {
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
      rows: [{ kind: 'changed', oldNumber: 1, newNumber: 1, oldText: 'old', newText: 'new' }],
      truncated: false,
      truncationReason: null,
      raw: null,
      language: 'typescript',
    },
  };
}

function repoRow(path: string, head: string): Repository {
  return {
    id: path,
    name: source(path).name,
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
    groupIds: [],
    kind: 'other',
    machine: source(path).machine,
    machineId: null,
    stateToken: 'token',
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe('useHistoryStore', () => {
  let store: ReturnType<typeof useHistoryStore>;
  let repoStore: ReturnType<typeof useRepoStore>;

  beforeEach(() => {
    setActivePinia(createPinia());
    setLanguage('en');
    queryHistory.mockReset();
    reviewProject.mockReset();
    reviewFile.mockReset();
    reviewProject.mockImplementation(async (request: { path: string }) =>
      comparison(request.path, [fileEntry()]),
    );
    reviewFile.mockImplementation(async (request: { filePath: string }) =>
      preview(request.filePath),
    );
    store = useHistoryStore();
    repoStore = useRepoStore();
    repoStore.repositories = [repoRow('/srv/a', 'a'.repeat(40)), repoRow('box:/srv/b', 'b'.repeat(40))];
  });

  describe('US1 repository scope', () => {
    it('opens a repository scope, loads entries/sources, and selects the first entry', async () => {
      const a = source('/srv/a');
      const first = entry('/srv/a', 'a1'.padEnd(40, '1'), 100);
      const second = entry('/srv/a', 'a2'.padEnd(40, '2'), 90);
      queryHistory.mockResolvedValue(
        page([first, second], {
          hasMore: true,
          cursors: [sourceCursor(a, 'a'.repeat(40))],
          sources: [okStatus(a)],
        }),
      );

      await store.openRepoScope('/srv/a');
      await flushPromises();

      expect(store.open).toBe(true);
      expect(store.originRepoKey).toBe('/srv/a');
      expect(store.scope).toEqual({ kind: 'repo', repoKey: '/srv/a' });
      expect(queryHistory).toHaveBeenCalledWith(
        expect.objectContaining({
          scope: { kind: 'repo', repoKey: '/srv/a' },
          repositories: ['/srv/a', 'box:/srv/b'],
          continuation: null,
          pageSize: 50,
        }),
      );
      expect(store.entries).toEqual([first, second]);
      expect(store.hasMore).toBe(true);
      expect(store.sources.get('/srv/a')?.state).toBe('ok');
      expect(store.selectedEntryKey).toBe(first.repoKey + '\0' + first.hash);
      expect(store.selectedEntry).toEqual(first);
      expect(reviewProject).toHaveBeenCalledWith({
        path: '/srv/a',
        mode: 'save',
        commitHash: first.hash,
      });
      expect(store.selectedComparison?.state).toBe('ready');
    });

    it('caches comparisons and previews per entry key/file', async () => {
      const a = source('/srv/a');
      const first = entry('/srv/a', 'a1'.padEnd(40, '1'), 100);
      const second = entry('/srv/a', 'a2'.padEnd(40, '2'), 90);
      queryHistory.mockResolvedValue(page([first, second], { sources: [okStatus(a)] }));
      reviewFile.mockImplementation(async (request: { filePath: string }) =>
        preview(request.filePath),
      );

      await store.openRepoScope('/srv/a');
      await flushPromises();
      const firstKey = first.repoKey + '\0' + first.hash;
      const secondKey = second.repoKey + '\0' + second.hash;

      expect(store.comparisons.get(firstKey)).toBeDefined();
      expect(store.selectedFile).toBe('file.ts');

      store.selectEntry(secondKey);
      await flushPromises();
      expect(reviewProject).toHaveBeenCalledTimes(2);
      expect(store.comparisons.get(secondKey)).toBeDefined();

      const callsAfterSecond = reviewProject.mock.calls.length;
      store.selectEntry(firstKey);
      await flushPromises();
      store.selectEntry(secondKey);
      await flushPromises();
      expect(reviewProject.mock.calls.length).toBe(callsAfterSecond);

      store.selectFile('file.ts');
      await flushPromises();
      const previewCalls = reviewFile.mock.calls.length;
      store.selectFile('file.ts');
      await flushPromises();
      expect(reviewFile.mock.calls.length).toBe(previewCalls);
    });

    it('discards out-of-order detail responses using request ids', async () => {
      const a = source('/srv/a');
      const first = entry('/srv/a', 'a1'.padEnd(40, '1'), 100);
      const second = entry('/srv/a', 'a2'.padEnd(40, '2'), 90);
      queryHistory.mockResolvedValue(page([first, second], { sources: [okStatus(a)] }));
      const firstRequest = deferred<ProjectComparison>();
      const secondRequest = deferred<ProjectComparison>();
      reviewProject.mockImplementation((request: { commitHash?: string }) =>
        request.commitHash === first.hash ? firstRequest.promise : secondRequest.promise,
      );

      await store.openRepoScope('/srv/a');
      const firstKey = first.repoKey + '\0' + first.hash;
      const secondKey = second.repoKey + '\0' + second.hash;
      store.selectEntry(secondKey);
      expect(store.loadingDetail).toBe(true);

      secondRequest.resolve(comparison('/srv/a', [fileEntry('second.ts')]));
      await flushPromises();
      expect(store.selectedEntryKey).toBe(secondKey);
      expect(store.selectedComparison?.files[0]?.path).toBe('second.ts');
      expect(store.loadingDetail).toBe(false);

      firstRequest.resolve(comparison('/srv/a', [fileEntry('first.ts')]));
      await flushPromises();
      expect(store.selectedEntryKey).toBe(secondKey);
      expect(store.selectedComparison?.files[0]?.path).toBe('second.ts');
      expect(store.comparisons.get(firstKey)).toBeDefined();
    });

    it('requests merge and root details with mode save and commitHash', async () => {
      const a = source('/srv/a');
      const merge = entry('/srv/a', 'a1'.padEnd(40, '1'), 100, { isMerge: true });
      const root = entry('/srv/a', 'a2'.padEnd(40, '2'), 90, { isRoot: true });
      queryHistory.mockResolvedValue(page([merge, root], { sources: [okStatus(a)] }));

      await store.openRepoScope('/srv/a');
      await flushPromises();
      store.selectEntry(root.repoKey + '\0' + root.hash);
      await flushPromises();

      expect(reviewProject).toHaveBeenCalledWith({
        path: '/srv/a',
        mode: 'save',
        commitHash: merge.hash,
      });
      expect(reviewProject).toHaveBeenCalledWith({
        path: '/srv/a',
        mode: 'save',
        commitHash: root.hash,
      });
    });

    it('clears all session state on close and never writes storage', async () => {
      const a = source('/srv/a');
      const first = entry('/srv/a', 'a1'.padEnd(40, '1'), 100);
      queryHistory.mockResolvedValue(page([first], { sources: [okStatus(a)] }));
      const setItem = vi.spyOn(Storage.prototype, 'setItem');
      const removeItem = vi.spyOn(Storage.prototype, 'removeItem');

      await store.openRepoScope('/srv/a');
      await flushPromises();
      store.stale = true;
      store.historyChanged = true;
      store.displayMode = 'unified';
      store.copyFeedback = 'x';
      store.close();

      expect(store.open).toBe(false);
      expect(store.originRepoKey).toBeNull();
      expect(store.scope).toEqual({ kind: 'all' });
      expect(store.groupFilterIds).toEqual([]);
      expect(store.catalogKeys).toEqual([]);
      expect(store.entries).toEqual([]);
      expect(store.sources.size).toBe(0);
      expect(store.cursors).toEqual([]);
      expect(store.hasMore).toBe(false);
      expect(store.loadedPages).toBe(0);
      expect(store.selectedEntryKey).toBeNull();
      expect(store.comparisons.size).toBe(0);
      expect(store.previews.size).toBe(0);
      expect(store.selectedFileByEntry.size).toBe(0);
      expect(store.displayMode).toBe('sideBySide');
      expect(store.stale).toBe(false);
      expect(store.historyChanged).toBe(false);
      expect(store.listError).toBeNull();
      expect(store.copyFeedback).toBeNull();
      expect(setItem).not.toHaveBeenCalled();
      expect(removeItem).not.toHaveBeenCalled();
    });
  });

  describe('US2 group scope and scope changes', () => {
    it('opens group scope, reloads after membership changes, and keeps origin repository', async () => {
      const a = source('/srv/a');
      const first = entry('/srv/a', 'a1'.padEnd(40, '1'), 100);
      const second = entry('box:/srv/b', 'b1'.padEnd(40, '1'), 110);
      repoStore.config.groups = [
        {
          id: 'g1',
          name: 'Group One',
          color: '#000',
          repoPaths: ['/srv/a'],
          settings: {
            syncBranching: true,
            autoStashOnSwitch: true,
            defaultBaseBranch: 'main',
          },
        },
      ];
      queryHistory.mockResolvedValueOnce(
        page([first], { sources: [okStatus(a)] }),
      );
      await store.openRepoScope('/srv/a');
      await flushPromises();
      expect(store.originRepoKey).toBe('/srv/a');

      queryHistory.mockResolvedValueOnce(
        page([first, second], {
          sources: [okStatus(a), okStatus(source('box:/srv/b'))],
        }),
      );
      await store.changeScope({ kind: 'group', groupId: 'g1' });
      await flushPromises();
      expect(store.scope).toEqual({ kind: 'group', groupId: 'g1' });
      expect(store.originRepoKey).toBe('/srv/a');
      expect(queryHistory).toHaveBeenLastCalledWith(
        expect.objectContaining({
          scope: { kind: 'group', groupId: 'g1' },
          continuation: null,
          groupFilterIds: [],
        }),
      );
      // Selection survives a scope change when the same entry exists.
      expect(store.selectedEntryKey).toBe(first.repoKey + '\0' + first.hash);

      queryHistory.mockResolvedValueOnce(page([], { sources: [] }));
      await store.changeScope({ kind: 'all' });
      await flushPromises();
      expect(store.originRepoKey).toBe('/srv/a');
      expect(store.selectedEntryKey).toBeNull();
      expect(store.selectedComparison).toBeNull();

      // Reloading via refresh uses the current catalog snapshot.
      repoStore.repositories = [repoRow('box:/srv/c', 'c'.repeat(40))];
      queryHistory.mockResolvedValueOnce(page([], { sources: [] }));
      await store.refresh();
      await flushPromises();
      expect(queryHistory).toHaveBeenLastCalledWith(
        expect.objectContaining({
          scope: { kind: 'all' },
          repositories: ['box:/srv/c'],
        }),
      );
    });

    it('merges source statuses by key on load more and preserves prior statuses', async () => {
      const a = source('/srv/a');
      const b = source('box:/srv/b');
      const first = entry('/srv/a', 'a1'.padEnd(40, '1'), 100);
      const second = entry('/srv/a', 'a2'.padEnd(40, '2'), 90);
      queryHistory.mockResolvedValueOnce(
        page([first], {
          hasMore: true,
          cursors: [sourceCursor(a, 'a'.repeat(40), 100, first.hash)],
          sources: [okStatus(a), errorStatus(b, 'machine-timeout')],
        }),
      );
      await store.openAllScope();
      await flushPromises();
      expect(store.unavailableSources).toHaveLength(1);
      expect(store.sources.get(b.key)?.state).toBe('unavailable');

      queryHistory.mockResolvedValueOnce(
        page([second], {
          hasMore: false,
          cursors: [sourceCursor(a, 'a'.repeat(40), 90, second.hash)],
          sources: [okStatus(a)],
        }),
      );
      await store.loadMore();
      await flushPromises();
      expect(store.sources.get(a.key)?.state).toBe('ok');
      expect(store.sources.get(b.key)?.state).toBe('unavailable');
      expect(store.sources.get(b.key)?.errorCode).toBe('machine-timeout');
      expect(store.unavailableSources).toHaveLength(1);
      expect(store.partialNotice?.names).toEqual(['b']);
      expect(store.entries.map((item) => item.hash)).toEqual([first.hash, second.hash]);
    });

    it('derives unavailableSources, visibleSourceCount, and collision-aware display names', async () => {
      const local = source('/srv/one/shop');
      const remote = source('build-box:/srv/two/shop');
      queryHistory.mockResolvedValueOnce(
        page([entry('/srv/one/shop', 'a'.repeat(40), 10)], {
          sources: [okStatus(local), errorStatus(remote, 'machine-unreachable')],
        }),
      );
      await store.openGroupScope('g1');
      await flushPromises();

      expect(store.visibleSourceCount).toBe(2);
      expect(store.unavailableSources.map((item) => item.source.key)).toEqual([remote.key]);
      expect(store.displayNameByKey.get(local.key)).toBe('shop · one');
      expect(store.displayNameByKey.get(remote.key)).toBe('shop · two');
      expect(store.displaySources.get(remote.key)?.showMachine).toBe(true);
      expect(store.displaySources.get(remote.key)?.tooltip).toContain('/srv/two/shop');
      expect(store.displaySources.get(remote.key)?.tooltip).toContain('build-box');
    });
  });

  describe('US3 all repositories, filters, paging, stale, refresh', () => {
    it('supports multi-select group filters with union/dedupe and clear', async () => {
      const a = source('/srv/a');
      const first = entry('/srv/a', 'a1'.padEnd(40, '1'), 100);
      queryHistory.mockResolvedValue(page([first], { sources: [okStatus(a)] }));

      await store.openAllScope();
      await flushPromises();
      expect(store.groupFilterIds).toEqual([]);

      await store.toggleGroupFilter('g1');
      await flushPromises();
      expect(store.groupFilterIds).toEqual(['g1']);
      expect(queryHistory).toHaveBeenLastCalledWith(
        expect.objectContaining({ scope: { kind: 'all' }, groupFilterIds: ['g1'] }),
      );

      await store.toggleGroupFilter('g2');
      await flushPromises();
      expect(store.groupFilterIds).toEqual(['g1', 'g2']);

      await store.setGroupFilterIds(['g1', 'g1']);
      await flushPromises();
      expect(store.groupFilterIds).toEqual(['g1']);

      await store.clearGroupFilters();
      await flushPromises();
      expect(store.groupFilterIds).toEqual([]);
      expect(queryHistory).toHaveBeenLastCalledWith(
        expect.objectContaining({ groupFilterIds: [] }),
      );
    });

    it('appends load more pages with defensive duplicate skipping and frozen cursors', async () => {
      const a = source('/srv/a');
      const first = entry('/srv/a', 'a1'.padEnd(40, '1'), 100);
      const second = entry('/srv/a', 'a2'.padEnd(40, '2'), 90);
      const third = entry('/srv/a', 'a3'.padEnd(40, '3'), 80);
      const cursors = [sourceCursor(a, 'a'.repeat(40), 100, first.hash)];
      queryHistory.mockResolvedValueOnce(
        page([first], { hasMore: true, cursors, sources: [okStatus(a)] }),
      );
      await store.openAllScope();
      await flushPromises();

      queryHistory.mockResolvedValueOnce(
        page([first, second, third], {
          hasMore: false,
          cursors: [sourceCursor(a, 'a'.repeat(40), 80, third.hash)],
          sources: [okStatus(a)],
        }),
      );
      await store.loadMore();
      await flushPromises();

      expect(queryHistory).toHaveBeenLastCalledWith(
        expect.objectContaining({
          continuation: { sources: cursors },
        }),
      );
      expect(store.entries.map((item) => item.hash)).toEqual([
        first.hash,
        second.hash,
        third.hash,
      ]);
      expect(store.loadedPages).toBe(2);
      expect(store.hasMore).toBe(false);
    });

    it('marks stale when a source head changes without mutating rows, cursors, or selection', async () => {
      const a = source('/srv/a');
      const first = entry('/srv/a', 'a1'.padEnd(40, '1'), 100);
      const cursors = [sourceCursor(a, 'a'.repeat(40), 100, first.hash)];
      queryHistory.mockResolvedValue(
        page([first], { hasMore: true, cursors, sources: [okStatus(a)] }),
      );

      await store.openAllScope();
      await flushPromises();
      const entriesBefore = store.entries;
      const cursorsBefore = store.cursors;
      const selectedBefore = store.selectedEntryKey;

      const marked = store.markStaleIfHeadChanged('/srv/a', 'c'.repeat(40));
      expect(marked).toBe(true);
      expect(store.stale).toBe(true);
      expect(store.entries).toBe(entriesBefore);
      expect(store.cursors).toBe(cursorsBefore);
      expect(store.selectedEntryKey).toBe(selectedBefore);

      expect(store.markStaleIfHeadChanged('/srv/unknown', 'd'.repeat(40))).toBe(false);
      expect(store.markStaleIfHeadChanged('/srv/a', 'c'.repeat(40))).toBe(false);
    });

    it('refreshes the loaded window, walking continuation until the old selection position', async () => {
      const a = source('/srv/a');
      const old1 = entry('/srv/a', 'a1'.padEnd(40, '1'), 100);
      const old2 = entry('/srv/a', 'a2'.padEnd(40, '2'), 90);
      const old3 = entry('/srv/a', 'a3'.padEnd(40, '3'), 80);
      const fresh = entry('/srv/a', 'a4'.padEnd(40, '4'), 110);
      const cursor1 = sourceCursor(a, 'a'.repeat(40), 90, old2.hash);
      queryHistory.mockResolvedValueOnce(
        page([old1], {
          hasMore: true,
          cursors: [sourceCursor(a, 'a'.repeat(40), 100, old1.hash)],
          sources: [okStatus(a)],
        }),
      );

      await store.openAllScope();
      await flushPromises();
      store.entries = [old1, old2];
      store.cursors = [cursor1];
      store.hasMore = true;
      store.loadedPages = 1;
      store.stale = true;
      store.selectEntry(old2.repoKey + '\0' + old2.hash);
      await flushPromises();
      reviewProject.mockClear();

      const firstRefreshCursor = sourceCursor(a, 'f'.repeat(40), 100, old1.hash);
      queryHistory.mockResolvedValueOnce(
        page([fresh, old1], {
          hasMore: true,
          cursors: [firstRefreshCursor],
          sources: [okStatus(a)],
        }),
      );
      queryHistory.mockResolvedValueOnce(
        page([old2, old3], {
          hasMore: false,
          cursors: [sourceCursor(a, 'f'.repeat(40), 80, old3.hash)],
          sources: [okStatus(a)],
        }),
      );

      await store.refresh();
      await flushPromises();

      expect(queryHistory).toHaveBeenCalledTimes(3);
      expect(queryHistory).toHaveBeenLastCalledWith(
        expect.objectContaining({
          continuation: { sources: [firstRefreshCursor] },
        }),
      );
      expect(store.entries.map((item) => item.hash)).toEqual([
        fresh.hash,
        old1.hash,
        old2.hash,
        old3.hash,
      ]);
      expect(store.loadedPages).toBe(2);
      expect(store.selectedEntryKey).toBe(old2.repoKey + '\0' + old2.hash);
      expect(store.stale).toBe(false);
      expect(store.historyChanged).toBe(false);
      // Selection survived: its cached comparison was not fetched again.
      expect(store.comparisons.has(old2.repoKey + '\0' + old2.hash)).toBe(true);
    });

    it('clears the removed selection cache, sets historyChanged, and selects the nearest survivor', async () => {
      const a = source('/srv/a');
      const e0 = entry('/srv/a', 'a0'.padEnd(40, '0'), 100);
      const e1 = entry('/srv/a', 'a1'.padEnd(40, '1'), 90);
      const e2 = entry('/srv/a', 'a2'.padEnd(40, '2'), 80);
      queryHistory.mockResolvedValueOnce(
        page([e1], { sources: [okStatus(a)], cursors: [sourceCursor(a, 'a'.repeat(40))] }),
      );
      await store.openAllScope();
      await flushPromises();
      const e1Key = e1.repoKey + '\0' + e1.hash;
      const e0Key = e0.repoKey + '\0' + e0.hash;
      const e2Key = e2.repoKey + '\0' + e2.hash;
      store.entries = [e0, e1, e2];
      store.selectedEntryKey = e1Key;
      store.comparisons = new Map([
        [e1Key, comparison('/srv/a', [fileEntry('gone.ts')])],
        [e2Key, comparison('/srv/a', [fileEntry('e2.ts')])],
      ]);
      store.previews = new Map([
        [e1Key + '\0gone.ts', preview('gone.ts')],
        [e2Key + '\0e2.ts', preview('e2.ts')],
      ]);
      store.selectedFileByEntry = new Map([[e1Key, 'gone.ts']]);
      reviewProject.mockClear();
      reviewFile.mockClear();

      queryHistory.mockResolvedValueOnce(
        page([e0, e2], { sources: [okStatus(a)] }),
      );
      await store.refresh();
      await flushPromises();

      expect(store.historyChanged).toBe(true);
      expect(store.comparisons.has(e1Key)).toBe(false);
      expect(store.previews.has(e1Key + '\0gone.ts')).toBe(false);
      expect(store.comparisons.has(e2Key)).toBe(true);
      expect(store.selectedEntryKey).toBe(e2Key);
      expect(reviewProject).not.toHaveBeenCalledWith(
        expect.objectContaining({ commitHash: e2.hash }),
      );

      // If every old entry disappeared the detail selection becomes empty.
      queryHistory.mockResolvedValueOnce(page([], { sources: [okStatus(a)] }));
      await store.refresh();
      await flushPromises();
      expect(store.historyChanged).toBe(true);
      expect(store.selectedEntryKey).toBeNull();
      expect(store.selectedComparison).toBeNull();
      expect(store.comparisons.has(e0Key)).toBe(false);
    });

    it('merges unavailable/timeout source statuses and exposes partial notices', async () => {
      const a = source('/srv/a');
      const b = source('box:/srv/b');
      queryHistory.mockResolvedValueOnce(
        page([entry('/srv/a', 'a1'.padEnd(40, '1'), 100)], {
          hasMore: true,
          cursors: [sourceCursor(a, 'a'.repeat(40), 100, 'a1'.padEnd(40, '1'))],
          sources: [okStatus(a), okStatus(b)],
        }),
      );
      await store.openAllScope();
      await flushPromises();
      expect(store.partialNotice).toBeNull();

      queryHistory.mockResolvedValueOnce(
        page([], {
          hasMore: false,
          cursors: [sourceCursor(a, 'a'.repeat(40), 100, 'a1'.padEnd(40, '1'))],
          sources: [okStatus(a), errorStatus(b, 'history-timeout')],
        }),
      );
      await store.loadMore();
      await flushPromises();
      expect(store.sources.get(b.key)?.errorCode).toBe('history-timeout');
      expect(store.partialNotice?.names).toEqual(['b']);
      expect(store.unavailableSources).toHaveLength(1);
      // Existing rows remain usable.
      expect(store.entries).toHaveLength(1);
    });

    it('shows a list error on command failure and clears it on retry', async () => {
      const a = source('/srv/a');
      queryHistory.mockRejectedValueOnce(new Error('group-not-found'));
      await store.openAllScope();
      await flushPromises();
      expect(store.listError).toContain('group-not-found');
      expect(store.loadingList).toBe(false);

      queryHistory.mockResolvedValueOnce(
        page([entry('/srv/a', 'a1'.padEnd(40, '1'), 100)], { sources: [okStatus(a)] }),
      );
      await store.retryList();
      await flushPromises();
      expect(store.listError).toBeNull();
      expect(store.entries).toHaveLength(1);
    });

    it('closes the session after all-scope activity', async () => {
      const a = source('/srv/a');
      queryHistory.mockResolvedValue(
        page([entry('/srv/a', 'a1'.padEnd(40, '1'), 100)], {
          sources: [okStatus(a)],
          cursors: [sourceCursor(a, 'a'.repeat(40), 100, 'a1'.padEnd(40, '1'))],
        }),
      );
      await store.openAllScope();
      await flushPromises();
      await store.toggleGroupFilter('g1');
      await flushPromises();
      store.close();
      expect(store.open).toBe(false);
      expect(store.entries).toEqual([]);
      expect(store.sources.size).toBe(0);
      expect(store.cursors).toEqual([]);
      expect(store.groupFilterIds).toEqual([]);
      expect(store.selectedEntryKey).toBeNull();
    });
  });
});
