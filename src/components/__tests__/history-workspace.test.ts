import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import HistoryWorkspace from '../HistoryWorkspace.vue';
import RepoListTable from '../RepoListTable.vue';
import { useHistoryStore } from '../../stores/historyStore';
import { useRepoStore } from '../../stores/repoStore';
import { setLanguage } from '../../lib/i18n';
import { entryKeyOf } from '../../lib/history';
import type {
  DiffFileEntry,
  FilePreview,
  HistoryEntry,
  HistoryPage,
  HistorySource,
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

function historyEntry(repoKey: string, hash: string, timestamp: number): HistoryEntry {
  return {
    repoKey,
    repoName: source(repoKey).name,
    machine: source(repoKey).machine,
    hash,
    shortHash: hash.slice(0, 7),
    message: `Save ${hash.slice(0, 4)}`,
    author: 'Author',
    timestamp,
    isMerge: false,
    isRoot: false,
  };
}

function repository(path: string, name: string): Repository {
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
    machine: null,
    machineId: null,
    stateToken: 'token',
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

function comparisonFor(path: string, commitHash: string): ProjectComparison {
  const fileName = `${commitHash.slice(0, 4)}.ts`;
  return {
    path,
    name: path.split('/').pop() ?? path,
    mode: 'save',
    state: 'ready',
    files: [fileEntry(fileName)],
    summary: { fileCount: 1, addedLines: 1, removedLines: 1 },
    saved: { hash: commitHash, message: 'save', timestamp: 1_700_000_000 },
    error: null,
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
      rows: [{ kind: 'changed', oldNumber: 1, newNumber: 1, oldText: 'before', newText: 'after' }],
      truncated: false,
      truncationReason: null,
      raw: 'before\nafter\n',
      language: 'typescript',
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

function buttonByText(text: string): HTMLButtonElement | undefined {
  return Array.from(document.querySelectorAll('button')).find(
    (button) => button.textContent?.trim() === text,
  );
}

beforeEach(() => {
  setActivePinia(createPinia());
  setLanguage('en');
  queryHistory.mockReset();
  reviewProject.mockReset();
  reviewFile.mockReset();
  reviewProject.mockImplementation(
    async (request: { path: string; commitHash?: string }) =>
      comparisonFor(request.path, request.commitHash ?? ''),
  );
  reviewFile.mockImplementation(async (request: { filePath: string }) =>
    previewFor(request.filePath),
  );
  document.body.innerHTML = '';
  activeWrappers = [];

  const repoStore = useRepoStore();
  repoStore.repositories = [repository('/srv/alpha', 'alpha')];
  repoStore.config.groups = [];
  repoStore.selectedGroupId = 'group-x';
});

afterEach(() => {
  for (const wrapper of activeWrappers) wrapper.unmount();
  activeWrappers = [];
  document.body.innerHTML = '';
});

describe('HistoryWorkspace and row entry points', () => {
  it.each(['group', 'browse'] as const)(
    'opens repository history from a %s table row and updates the detail on selection',
    async (actions) => {
      const repoStore = useRepoStore();
      const historyStore = useHistoryStore();
      const first = historyEntry('/srv/alpha', '1'.repeat(40), 1_700_000_000);
      const second = historyEntry('/srv/alpha', '2'.repeat(40), 1_700_000_000 - 60);
      const a = source('/srv/alpha');
      const response: HistoryPage = {
        entries: [first, second],
        hasMore: false,
        cursors: [],
        sources: [okStatus(a)],
      };
      queryHistory.mockResolvedValue(response);

      const tableWrapper = mount(RepoListTable, {
        props: { repos: [repository('/srv/alpha', 'alpha')], actions },
        attachTo: document.body,
      });
      const workspaceWrapper = mount(HistoryWorkspace, { attachTo: document.body });
      activeWrappers.push(tableWrapper, workspaceWrapper);

      const opener = buttonByLabel('Open history for alpha');
      expect(opener).toBeDefined();
      opener?.focus();
      opener?.click();
      await flushPromises();

      expect(historyStore.open).toBe(true);
      expect(historyStore.scope).toEqual({ kind: 'repo', repoKey: '/srv/alpha' });
      expect(historyStore.originRepoKey).toBe('/srv/alpha');
      expect(repoStore.selectedGroupId).toBe('group-x');
      expect(queryHistory).toHaveBeenCalledWith(
        expect.objectContaining({ scope: { kind: 'repo', repoKey: '/srv/alpha' } }),
      );

      // The header names the active repository scope and there is one modal.
      expect(bodyText()).toContain('History');
      expect(bodyText()).toContain('Project alpha');
      expect(document.querySelectorAll('[role="dialog"]')).toHaveLength(1);

      // Master-detail: selecting another entry updates the detail in place.
      expect(bodyText()).toContain('Save 1111');
      expect(bodyText()).toContain('1111.ts');
      const rows = document.querySelectorAll<HTMLElement>('[role="grid"] tbody tr');
      expect(rows).toHaveLength(2);
      rows[1].click();
      await flushPromises();
      expect(historyStore.selectedEntryKey).toBe(entryKeyOf(second));
      expect(bodyText()).toContain('Save 2222');
      expect(bodyText()).toContain('2222.ts');
      expect(document.querySelectorAll('[role="dialog"]')).toHaveLength(1);

      // Closing clears the session and returns focus to the opener control.
      const close = buttonByText('Close history');
      expect(close).toBeDefined();
      close?.click();
      await flushPromises();
      expect(historyStore.open).toBe(false);
      expect(historyStore.entries).toEqual([]);
      expect(document.querySelectorAll('[role="dialog"]')).toHaveLength(0);
      expect(document.activeElement).toBe(opener);
    },
  );

  it('does not alter an existing review modal session when opening history', async () => {
    const repoStore = useRepoStore();
    const historyStore = useHistoryStore();
    const first = historyEntry('/srv/alpha', '1'.repeat(40), 1_700_000_000);
    queryHistory.mockResolvedValue({
      entries: [first],
      hasMore: false,
      cursors: [],
      sources: [okStatus(source('/srv/alpha'))],
    });
    repoStore.reviewOpen = true;
    repoStore.reviewProjects = [{ path: '/srv/other', name: 'other' }];

    const tableWrapper = mount(RepoListTable, {
      props: { repos: [repository('/srv/alpha', 'alpha')], actions: 'group' },
      attachTo: document.body,
    });
    const workspaceWrapper = mount(HistoryWorkspace, { attachTo: document.body });
    activeWrappers.push(tableWrapper, workspaceWrapper);

    buttonByLabel('Open history for alpha')?.click();
    await flushPromises();
    expect(historyStore.open).toBe(true);
    expect(repoStore.reviewOpen).toBe(true);
    expect(repoStore.reviewProjects).toEqual([{ path: '/srv/other', name: 'other' }]);
  });
});
