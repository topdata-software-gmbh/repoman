import { computed, ref } from 'vue';
import { defineStore } from 'pinia';
import { backend } from '../lib/backend';
import {
  copyShortHash,
  deriveHistoryEmptyState,
  deriveHistoryPartialNotice,
  displayShortHash,
  entryKey,
  entryKeyOf,
  entryOrderCompare,
  historyDisplaySourceMap,
  type HistoryDisplaySource,
  type HistoryEmptyState,
  type HistoryPartialNotice,
} from '../lib/history';
import { useRepoStore } from './repoStore';
import type {
  DiffFileEntry,
  DisplayMode,
  FilePreview,
  HistoryContinuation,
  HistoryEntry,
  HistoryPage,
  HistoryRequest,
  HistoryScope,
  HistorySource,
  HistorySourceCursor,
  HistorySourceStatus,
  ProjectComparison,
} from '../types/domain';

const HISTORY_DEFAULT_PAGE_SIZE = 50;

function setMapEntry<T>(target: Map<string, T>, key: string, value: T): Map<string, T> {
  const next = new Map(target);
  next.set(key, value);
  return next;
}

function scopeKey(scope: HistoryScope): string {
  switch (scope.kind) {
    case 'repo':
      return `repo:${scope.repoKey}`;
    case 'group':
      return `group:${scope.groupId}`;
    default:
      return 'all';
  }
}

function fallbackPreview(entry: DiffFileEntry | undefined, filePath: string): FilePreview {
  return {
    path: filePath,
    oldPath: entry?.oldPath ?? null,
    status: entry?.status ?? 'modified',
    kind: 'text',
    whitespaceOnly: false,
    addedLines: entry?.addedLines ?? 0,
    removedLines: entry?.removedLines ?? 0,
    notice: 'missing',
    text: {
      rows: [],
      truncated: false,
      truncationReason: null,
      raw: null,
      language: null,
    },
  };
}

export const useHistoryStore = defineStore('history', () => {
  const repoStore = useRepoStore();

  // --- Session-only state (data-model E8); never persisted ---
  const open = ref(false);
  const originRepoKey = ref<string | null>(null);
  const scope = ref<HistoryScope>({ kind: 'all' });
  const groupFilterIds = ref<string[]>([]);
  const catalogKeys = ref<string[]>([]);
  const sources = ref<Map<string, HistorySourceStatus>>(new Map());
  const entries = ref<HistoryEntry[]>([]);
  const cursors = ref<HistorySourceCursor[]>([]);
  const hasMore = ref(false);
  const loadedPages = ref(0);
  const selectedEntryKey = ref<string | null>(null);
  const selectedFileByEntry = ref<Map<string, string | null>>(new Map());
  const comparisons = ref<Map<string, ProjectComparison | null>>(new Map());
  const previews = ref<Map<string, FilePreview | null>>(new Map());
  const displayMode = ref<DisplayMode>('sideBySide');
  const loadingList = ref(false);
  const loadingMore = ref(false);
  const loadingDetail = ref(false);
  const loadingFile = ref(false);
  const stale = ref(false);
  const historyChanged = ref(false);
  const listError = ref<string | null>(null);
  const copyFeedback = ref<string | null>(null);
  const copyError = ref<string | null>(null);
  const scrollResetToken = ref(0);

  let listRequestId = 0;
  let openerElement: HTMLElement | null = null;
  let knownHeads = new Map<string, string | null>();
  const detailRequestIds = new Map<string, number>();
  const fileRequestIds = new Map<string, number>();

  function captureOpener(explicit?: unknown): void {
    if (open.value) return;
    if (explicit instanceof HTMLElement) {
      openerElement = explicit;
      return;
    }
    if (typeof document === 'undefined') return;
    const active = document.activeElement;
    openerElement = active instanceof HTMLElement ? active : null;
  }

  function restoreOpenerFocus(): void {
    const target = openerElement;
    openerElement = null;
    if (target && target.isConnected !== false && typeof target.focus === 'function') {
      target.focus();
    }
  }

  function currentCatalogKeys(extraRepoKey?: string | null): string[] {
    const keys: string[] = [];
    const seen = new Set<string>();
    for (const repo of repoStore.repositories) {
      if (!seen.has(repo.path)) {
        seen.add(repo.path);
        keys.push(repo.path);
      }
    }
    if (extraRepoKey && !seen.has(extraRepoKey)) {
      keys.push(extraRepoKey);
    }
    return keys;
  }

  function resetKnownHeads(): void {
    knownHeads = new Map();
    for (const key of sources.value.keys()) {
      const repo = repoStore.repositories.find((candidate) => candidate.path === key);
      if (repo) knownHeads.set(key, repo.state.headCommitHash || null);
    }
  }

  function clearDetailCache(key: string): void {
    const nextComparisons = new Map(comparisons.value);
    nextComparisons.delete(key);
    comparisons.value = nextComparisons;

    const nextFiles = new Map(selectedFileByEntry.value);
    nextFiles.delete(key);
    selectedFileByEntry.value = nextFiles;

    const nextPreviews = new Map(previews.value);
    const prefix = `${key}\0`;
    for (const previewKey of [...nextPreviews.keys()]) {
      if (previewKey.startsWith(prefix)) nextPreviews.delete(previewKey);
    }
    previews.value = nextPreviews;
  }

  function resetSessionState(): void {
    sources.value = new Map();
    entries.value = [];
    cursors.value = [];
    hasMore.value = false;
    loadedPages.value = 0;
    selectedEntryKey.value = null;
    selectedFileByEntry.value = new Map();
    comparisons.value = new Map();
    previews.value = new Map();
    displayMode.value = 'sideBySide';
    loadingList.value = false;
    loadingMore.value = false;
    loadingDetail.value = false;
    loadingFile.value = false;
    stale.value = false;
    historyChanged.value = false;
    listError.value = null;
    copyFeedback.value = null;
    copyError.value = null;
    scrollResetToken.value = 0;
    knownHeads = new Map();
    detailRequestIds.clear();
    fileRequestIds.clear();
  }

  function close(): void {
    listRequestId += 1;
    resetSessionState();
    open.value = false;
    originRepoKey.value = null;
    scope.value = { kind: 'all' };
    groupFilterIds.value = [];
    catalogKeys.value = [];
  }

  async function loadPreview(entryKeyValue: string, filePath: string): Promise<void> {
    const previewKey = `${entryKeyValue}\0${filePath}`;
    if (previews.value.get(previewKey)) return;
    const entry = entries.value.find((candidate) => entryKeyOf(candidate) === entryKeyValue);
    if (!entry) return;
    const comparison = comparisons.value.get(entryKeyValue);
    const fileEntry = comparison?.files.find((file) => file.path === filePath);
    const requestId = (fileRequestIds.get(previewKey) ?? 0) + 1;
    fileRequestIds.set(previewKey, requestId);

    const isCurrent = (): boolean =>
      selectedEntryKey.value === entryKeyValue &&
      selectedFileByEntry.value.get(entryKeyValue) === filePath;
    if (isCurrent()) loadingFile.value = true;

    try {
      const preview = await backend.reviewFile({
        path: entry.repoKey,
        mode: 'save',
        commitHash: entry.hash,
        filePath,
        oldPath: fileEntry?.oldPath ?? null,
      });
      if (!preview || typeof preview.path !== 'string') {
        throw new Error('invalid preview response');
      }
      if (!open.value || fileRequestIds.get(previewKey) !== requestId) return;
      previews.value = setMapEntry(previews.value, previewKey, preview);
      if (isCurrent()) loadingFile.value = false;
    } catch {
      if (!open.value || fileRequestIds.get(previewKey) !== requestId) return;
      previews.value = setMapEntry(
        previews.value,
        previewKey,
        fallbackPreview(fileEntry, filePath),
      );
      if (isCurrent()) loadingFile.value = false;
    }
  }

  async function loadDetail(entryKeyValue: string): Promise<void> {
    if (!open.value) return;
    const entry = entries.value.find((candidate) => entryKeyOf(candidate) === entryKeyValue);
    if (!entry) return;
    const requestId = (detailRequestIds.get(entryKeyValue) ?? 0) + 1;
    detailRequestIds.set(entryKeyValue, requestId);
    if (selectedEntryKey.value === entryKeyValue) {
      loadingDetail.value = true;
      loadingFile.value = false;
    }

    try {
      const comparison = await backend.reviewProject({
        path: entry.repoKey,
        mode: 'save',
        commitHash: entry.hash,
      });
      if (!comparison || !Array.isArray(comparison.files)) {
        throw new Error('invalid comparison response');
      }
      if (!open.value || detailRequestIds.get(entryKeyValue) !== requestId) return;
      comparisons.value = setMapEntry(comparisons.value, entryKeyValue, comparison);
      if (selectedEntryKey.value === entryKeyValue) {
        loadingDetail.value = false;
        const selected = selectedFileByEntry.value.get(entryKeyValue) ?? null;
        const nextFile =
          selected && comparison.files.some((file) => file.path === selected)
            ? selected
            : (comparison.files[0]?.path ?? null);
        if (nextFile !== selected) {
          selectedFileByEntry.value = setMapEntry(
            selectedFileByEntry.value,
            entryKeyValue,
            nextFile,
          );
        }
        if (nextFile) void loadPreview(entryKeyValue, nextFile);
      }
    } catch (error) {
      if (!open.value || detailRequestIds.get(entryKeyValue) !== requestId) return;
      const fallback: ProjectComparison = {
        path: entry.repoKey,
        name: entry.repoName,
        mode: 'save',
        state: 'unavailable',
        files: [],
        summary: { fileCount: 0, addedLines: 0, removedLines: 0 },
        saved: null,
        error: { code: String(error).trim() || 'unknown' },
        machine: entry.machine,
      };
      comparisons.value = setMapEntry(comparisons.value, entryKeyValue, fallback);
      if (selectedEntryKey.value === entryKeyValue) loadingDetail.value = false;
    }
  }

  function activateSelectedEntry(): void {
    const key = selectedEntryKey.value;
    if (!key) {
      loadingDetail.value = false;
      loadingFile.value = false;
      return;
    }
    const cached = comparisons.value.get(key);
    if (cached) {
      loadingDetail.value = false;
      const selected = selectedFileByEntry.value.get(key) ?? null;
      const nextFile =
        selected && cached.files.some((file) => file.path === selected)
          ? selected
          : (cached.files[0]?.path ?? null);
      if (nextFile !== selected) {
        selectedFileByEntry.value = setMapEntry(selectedFileByEntry.value, key, nextFile);
      }
      if (nextFile) void loadPreview(key, nextFile);
      return;
    }
    void loadDetail(key);
  }

  function selectEntry(key: string | null): void {
    if (!open.value) return;
    if (key !== null && !entries.value.some((entry) => entryKeyOf(entry) === key)) return;
    if (selectedEntryKey.value === key) {
      if (key) activateSelectedEntry();
      return;
    }
    selectedEntryKey.value = key;
    loadingFile.value = false;
    activateSelectedEntry();
  }

  function selectFile(path: string): void {
    const key = selectedEntryKey.value;
    if (!key) return;
    selectedFileByEntry.value = setMapEntry(selectedFileByEntry.value, key, path);
    void loadPreview(key, path);
  }

  function applyFreshPage(
    page: HistoryPage,
    preserveSelection: boolean,
    previousKey: string | null,
  ): void {
    entries.value = page.entries;
    cursors.value = page.cursors;
    hasMore.value = page.hasMore;
    loadedPages.value = 1;
    sources.value = new Map(page.sources.map((status) => [status.source.key, status]));
    loadingList.value = false;
    loadingMore.value = false;
    listError.value = null;
    stale.value = false;
    historyChanged.value = false;
    resetKnownHeads();

    const keys = new Set(page.entries.map(entryKeyOf));
    let nextKey: string | null = null;
    if (preserveSelection && previousKey && keys.has(previousKey)) {
      nextKey = previousKey;
    } else if (page.entries.length > 0) {
      nextKey = entryKeyOf(page.entries[0]);
    }
    selectedEntryKey.value = nextKey;
    loadingDetail.value = false;
    loadingFile.value = false;
    if (nextKey) activateSelectedEntry();
  }

  async function loadFreshList(options: {
    preserveSelection: boolean;
    clearBefore: boolean;
  }): Promise<void> {
    const requestId = ++listRequestId;
    const targetScope = scope.value;
    const previousKey = selectedEntryKey.value;
    const keys = currentCatalogKeys(targetScope.kind === 'repo' ? targetScope.repoKey : null);
    catalogKeys.value = keys;
    const filterIds =
      targetScope.kind === 'all' ? [...new Set(groupFilterIds.value)] : [];

    if (options.clearBefore) {
      entries.value = [];
      cursors.value = [];
      hasMore.value = false;
      sources.value = new Map();
      loadedPages.value = 0;
      loadingMore.value = false;
      loadingDetail.value = false;
      loadingFile.value = false;
    }
    loadingList.value = true;
    listError.value = null;
    stale.value = false;
    historyChanged.value = false;

    const request: HistoryRequest = {
      scope: targetScope,
      groupFilterIds: filterIds,
      repositories: keys,
      continuation: null,
      pageSize: HISTORY_DEFAULT_PAGE_SIZE,
    };

    try {
      const page = await backend.queryHistory(request);
      if (!page || !Array.isArray(page.entries)) {
        throw new Error('invalid history response');
      }
      if (!open.value || requestId !== listRequestId) return;
      applyFreshPage(page, options.preserveSelection, previousKey);
    } catch (error) {
      if (!open.value || requestId !== listRequestId) return;
      loadingList.value = false;
      loadingMore.value = false;
      listError.value = String(error);
      if (options.clearBefore) {
        selectedEntryKey.value = null;
        loadingDetail.value = false;
        loadingFile.value = false;
      }
    }
  }

  async function openScope(
    nextScope: HistoryScope,
    options: {
      originRepoKey?: string | null;
      groupFilterIds?: string[];
      opener?: unknown;
    } = {},
  ): Promise<void> {
    captureOpener(options.opener);
    listRequestId += 1;
    resetSessionState();
    open.value = true;
    originRepoKey.value =
      options.originRepoKey !== undefined
        ? options.originRepoKey
        : nextScope.kind === 'repo'
          ? nextScope.repoKey
          : null;
    scope.value = nextScope;
    groupFilterIds.value =
      nextScope.kind === 'all' ? [...new Set(options.groupFilterIds ?? [])] : [];
    await loadFreshList({ preserveSelection: false, clearBefore: true });
  }

  function openRepoScope(repoKey: string, opener?: unknown): Promise<void> {
    return openScope(
      { kind: 'repo', repoKey },
      { originRepoKey: repoKey, opener },
    );
  }

  function openGroupScope(groupId: string, opener?: unknown): Promise<void> {
    return openScope(
      { kind: 'group', groupId },
      { originRepoKey: null, opener },
    );
  }

  function openAllScope(opener?: unknown): Promise<void> {
    return openScope(
      { kind: 'all' },
      { originRepoKey: null, groupFilterIds: [], opener },
    );
  }

  async function changeScope(nextScope: HistoryScope): Promise<void> {
    if (!open.value) return;
    if (scopeKey(nextScope) === scopeKey(scope.value)) return;
    scope.value = nextScope;
    scrollResetToken.value += 1;
    await loadFreshList({ preserveSelection: true, clearBefore: true });
  }

  async function setGroupFilterIds(ids: string[]): Promise<void> {
    const next = [...new Set(ids)];
    if (!open.value || scope.value.kind !== 'all') {
      groupFilterIds.value = next;
      return;
    }
    if (
      next.length === groupFilterIds.value.length &&
      next.every((id, index) => id === groupFilterIds.value[index])
    ) {
      return;
    }
    groupFilterIds.value = next;
    scrollResetToken.value += 1;
    await loadFreshList({ preserveSelection: true, clearBefore: true });
  }

  async function toggleGroupFilter(groupId: string): Promise<void> {
    const next = new Set(groupFilterIds.value);
    if (next.has(groupId)) next.delete(groupId);
    else next.add(groupId);
    await setGroupFilterIds([...next]);
  }

  async function clearGroupFilters(): Promise<void> {
    await setGroupFilterIds([]);
  }

  async function retryList(): Promise<void> {
    if (!open.value) return;
    await loadFreshList({ preserveSelection: true, clearBefore: false });
  }

  async function loadMore(): Promise<void> {
    if (!open.value || loadingList.value || loadingMore.value || !hasMore.value) return;
    if (cursors.value.length === 0) return;
    const requestId = ++listRequestId;
    const targetScope = scope.value;
    const continuation: HistoryContinuation = {
      sources: cursors.value.map((sourceCursor) => ({
        source: { ...sourceCursor.source },
        cursor: { ...sourceCursor.cursor },
      })),
    };
    const request: HistoryRequest = {
      scope: targetScope,
      groupFilterIds:
        targetScope.kind === 'all' ? [...new Set(groupFilterIds.value)] : [],
      repositories: [...catalogKeys.value],
      continuation,
      pageSize: HISTORY_DEFAULT_PAGE_SIZE,
    };
    loadingMore.value = true;
    listError.value = null;
    try {
      const page = await backend.queryHistory(request);
      if (!page || !Array.isArray(page.entries)) {
        throw new Error('invalid history response');
      }
      if (!open.value || requestId !== listRequestId) return;
      const nextSources = new Map(sources.value);
      for (const status of page.sources) nextSources.set(status.source.key, status);
      sources.value = nextSources;
      const seen = new Set(entries.value.map(entryKeyOf));
      const appended = page.entries.filter((entry) => {
        const key = entryKeyOf(entry);
        if (seen.has(key)) return false;
        seen.add(key);
        return true;
      });
      entries.value = [...entries.value, ...appended];
      cursors.value = page.cursors;
      hasMore.value = page.hasMore;
      loadedPages.value += 1;
      loadingMore.value = false;
    } catch (error) {
      if (!open.value || requestId !== listRequestId) return;
      loadingMore.value = false;
      listError.value = String(error);
    }
  }

  async function refresh(): Promise<void> {
    if (!open.value) return;
    const requestId = ++listRequestId;
    const oldEntries = [...entries.value];
    const oldSelectedKey = selectedEntryKey.value;
    const oldSelectedEntry =
      oldEntries.find((entry) => entryKeyOf(entry) === oldSelectedKey) ?? null;
    const oldSelectedIndex = oldSelectedKey
      ? oldEntries.findIndex((entry) => entryKeyOf(entry) === oldSelectedKey)
      : -1;
    const oldLoadedPages = Math.max(loadedPages.value, 1);

    const targetScope = scope.value;
    const keys = currentCatalogKeys(targetScope.kind === 'repo' ? targetScope.repoKey : null);
    catalogKeys.value = keys;
    const filterIds =
      targetScope.kind === 'all' ? [...new Set(groupFilterIds.value)] : [];
    loadingList.value = true;
    loadingMore.value = false;
    listError.value = null;

    const baseRequest: HistoryRequest = {
      scope: targetScope,
      groupFilterIds: filterIds,
      repositories: keys,
      continuation: null,
      pageSize: HISTORY_DEFAULT_PAGE_SIZE,
    };

    const nextSources = new Map<string, HistorySourceStatus>();
    const nextEntries: HistoryEntry[] = [];
    const seen = new Set<string>();
    let nextCursors: HistorySourceCursor[] = [];
    let nextHasMore = false;
    let pagesFetched = 0;
    let continuation: HistoryContinuation | null = null;

    try {
      while (true) {
        const request: HistoryRequest =
          continuation === null
            ? baseRequest
            : {
                scope: targetScope,
                groupFilterIds: filterIds,
                repositories: keys,
                continuation,
                pageSize: HISTORY_DEFAULT_PAGE_SIZE,
              };
        const page = await backend.queryHistory(request);
        if (!page || !Array.isArray(page.entries)) {
          throw new Error('invalid history response');
        }
        if (!open.value || requestId !== listRequestId) return;
        for (const status of page.sources) {
          nextSources.set(status.source.key, status);
        }
        for (const entry of page.entries) {
          const key = entryKeyOf(entry);
          if (seen.has(key)) continue;
          seen.add(key);
          nextEntries.push(entry);
        }
        nextCursors = page.cursors;
        nextHasMore = page.hasMore;
        pagesFetched += 1;

        const foundOldSelection =
          oldSelectedKey !== null && nextEntries.some((entry) => entryKeyOf(entry) === oldSelectedKey);
        const passedOldPosition =
          oldSelectedEntry !== null &&
          nextEntries.length > 0 &&
          entryOrderCompare(nextEntries[nextEntries.length - 1], oldSelectedEntry) > 0;
        const reachedWindow = pagesFetched >= oldLoadedPages;
        const selectionSettled =
          oldSelectedKey === null || foundOldSelection || passedOldPosition;

        if (!nextHasMore || (reachedWindow && selectionSettled)) break;
        if (nextCursors.length === 0) break;
        continuation = { sources: nextCursors };
      }

      if (!open.value || requestId !== listRequestId) return;

      const previousKeys = new Set(oldEntries.map(entryKeyOf));
      const currentKeys = new Set(nextEntries.map(entryKeyOf));
      const disappeared = [...previousKeys].some((key) => !currentKeys.has(key));
      for (const oldKey of previousKeys) {
        if (!currentKeys.has(oldKey)) clearDetailCache(oldKey);
      }

      entries.value = nextEntries;
      cursors.value = nextCursors;
      hasMore.value = nextHasMore;
      loadedPages.value = pagesFetched;
      sources.value = new Map(nextSources);
      loadingList.value = false;
      loadingMore.value = false;
      listError.value = null;
      stale.value = false;
      historyChanged.value = disappeared;
      resetKnownHeads();

      const selectionSurvived =
        oldSelectedKey !== null &&
        nextEntries.some((entry) => entryKeyOf(entry) === oldSelectedKey);
      if (selectionSurvived && oldSelectedKey) {
        selectedEntryKey.value = oldSelectedKey;
        loadingDetail.value = false;
        loadingFile.value = false;
        activateSelectedEntry();
      } else if (oldSelectedKey !== null) {
        const nextIndex =
          nextEntries.length > 0
            ? Math.min(Math.max(oldSelectedIndex, 0), nextEntries.length - 1)
            : -1;
        selectedEntryKey.value =
          nextIndex >= 0 ? entryKeyOf(nextEntries[nextIndex]) : null;
        loadingDetail.value = false;
        loadingFile.value = false;
        if (selectedEntryKey.value) activateSelectedEntry();
      } else if (nextEntries.length > 0) {
        selectedEntryKey.value = entryKeyOf(nextEntries[0]);
        loadingDetail.value = false;
        loadingFile.value = false;
        activateSelectedEntry();
      } else {
        selectedEntryKey.value = null;
        loadingDetail.value = false;
        loadingFile.value = false;
      }
    } catch (error) {
      if (!open.value || requestId !== listRequestId) return;
      loadingList.value = false;
      loadingMore.value = false;
      listError.value = String(error);
    }
  }

  function markStaleIfHeadChanged(key: string, newHead: string | null): boolean {
    if (!open.value) return false;
    if (!sources.value.has(key)) return false;
    const nextHead = newHead && newHead.length > 0 ? newHead : null;
    const previous = knownHeads.has(key)
      ? (knownHeads.get(key) ?? null)
      : (cursors.value.find((cursor) => cursor.source.key === key)?.cursor.anchor ?? null);
    knownHeads.set(key, nextHead);
    if (nextHead === null) return false;
    if (previous === nextHead) return false;
    stale.value = true;
    return true;
  }

  async function copyEntryHash(entry: HistoryEntry): Promise<boolean> {
    const key = entryKeyOf(entry);
    const ok = await copyShortHash(entry);
    if (ok) {
      copyFeedback.value = key;
      copyError.value = null;
    } else {
      copyFeedback.value = null;
      copyError.value = key;
    }
    return ok;
  }

  function setDisplayMode(mode: DisplayMode): void {
    displayMode.value = mode;
  }

  const selectedEntry = computed<HistoryEntry | null>(() => {
    const key = selectedEntryKey.value;
    if (!key) return null;
    return entries.value.find((entry) => entryKeyOf(entry) === key) ?? null;
  });

  const selectedSource = computed<HistorySource | null>(() => {
    const entry = selectedEntry.value;
    if (!entry) return null;
    return sources.value.get(entry.repoKey)?.source ?? null;
  });

  const unavailableSources = computed<HistorySourceStatus[]>(() =>
    [...sources.value.values()].filter((status) => status.state === 'unavailable'),
  );

  const visibleSourceCount = computed(() => sources.value.size);

  const displaySources = computed<Map<string, HistoryDisplaySource>>(() =>
    historyDisplaySourceMap([...sources.value.values()].map((status) => status.source)),
  );

  const displayNameByKey = computed<Map<string, string>>(
    () =>
      new Map(
        [...displaySources.value.entries()].map(([key, source]) => [key, source.label]),
      ),
  );

  const partialNotice = computed<HistoryPartialNotice | null>(() =>
    deriveHistoryPartialNotice(sources.value, displayNameByKey.value),
  );

  const emptyState = computed<HistoryEmptyState | null>(() =>
    deriveHistoryEmptyState({
      scope: scope.value,
      groupFilterIds: groupFilterIds.value,
      sources: sources.value,
      entries: entries.value,
      catalogKeys: catalogKeys.value,
      groups: repoStore.config.groups,
      loading: loadingList.value,
      listError: listError.value,
      displayNameByKey: displayNameByKey.value,
    }),
  );

  const selectedComparison = computed<ProjectComparison | null>(() => {
    const key = selectedEntryKey.value;
    if (!key) return null;
    return comparisons.value.get(key) ?? null;
  });

  const selectedFile = computed<string | null>(() => {
    const key = selectedEntryKey.value;
    if (!key) return null;
    return selectedFileByEntry.value.get(key) ?? null;
  });

  const selectedPreview = computed<FilePreview | null>(() => {
    const key = selectedEntryKey.value;
    const file = selectedFile.value;
    if (!key || !file) return null;
    return previews.value.get(`${key}\0${file}`) ?? null;
  });

  return {
    // State
    open,
    originRepoKey,
    scope,
    groupFilterIds,
    catalogKeys,
    sources,
    entries,
    cursors,
    hasMore,
    loadedPages,
    selectedEntryKey,
    selectedFileByEntry,
    comparisons,
    previews,
    displayMode,
    loadingList,
    loadingMore,
    loadingDetail,
    loadingFile,
    stale,
    historyChanged,
    listError,
    copyFeedback,
    copyError,
    scrollResetToken,
    // Derived
    selectedEntry,
    selectedSource,
    unavailableSources,
    visibleSourceCount,
    displaySources,
    displayNameByKey,
    partialNotice,
    emptyState,
    selectedComparison,
    selectedFile,
    selectedPreview,
    // Actions
    openScope,
    openRepoScope,
    openGroupScope,
    openAllScope,
    changeScope,
    setGroupFilterIds,
    toggleGroupFilter,
    clearGroupFilters,
    retryList,
    selectEntry,
    selectFile,
    loadMore,
    refresh,
    close,
    markStaleIfHeadChanged,
    copyEntryHash,
    setDisplayMode,
    restoreOpenerFocus,
    // Helpers exposed for components/tests
    entryKey,
    displayShortHash,
  };
});
