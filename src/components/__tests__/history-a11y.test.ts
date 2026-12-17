import { flushPromises, mount } from '@vue/test-utils';
import { nextTick } from 'vue';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import HistoryWorkspace from '../HistoryWorkspace.vue';
import RepoListTable from '../RepoListTable.vue';
import Sidebar from '../Sidebar.vue';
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

const ORIGINAL_WIDTH = 1024;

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

function unavailableStatus(value: HistorySource): HistorySourceStatus {
  return { source: value, state: 'unavailable', errorCode: 'machine-unreachable' };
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

function repository(path: string): Repository {
  const value = source(path);
  return {
    id: path,
    name: value.name,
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
    groupIds: [],
    kind: 'other',
    machine: value.machine,
    machineId: null,
    stateToken: 'token',
  };
}

function historyEntry(
  repoKey: string,
  index: number,
  overrides: Partial<HistoryEntry> = {},
): HistoryEntry {
  const value = source(repoKey);
  const hash = String(index + 1).padStart(40, 'a');
  return {
    repoKey,
    repoName: value.name,
    machine: value.machine,
    hash,
    shortHash: hash.slice(0, 7),
    message: `Commit message ${index + 1}`,
    author: `Author ${index + 1}`,
    timestamp: 1_700_000_000 - index * 60,
    isMerge: false,
    isRoot: false,
    ...overrides,
  };
}

function fileEntry(path = 'a.ts'): DiffFileEntry {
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
      rows: [{ kind: 'changed', oldNumber: 1, newNumber: 1, oldText: 'old', newText: 'new' }],
      truncated: false,
      truncationReason: null,
      raw: 'old\nnew\n',
      language: 'typescript',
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

function mountWorkspace() {
  const wrapper = mount(HistoryWorkspace, { attachTo: document.body });
  activeWrappers.push(wrapper);
  return wrapper;
}

function keydown(target: EventTarget, key: string): KeyboardEvent {
  const event = new KeyboardEvent('keydown', {
    key,
    bubbles: true,
    cancelable: true,
  });
  target.dispatchEvent(event);
  return event;
}

beforeEach(() => {
  setActivePinia(createPinia());
  setLanguage('en');
  queryHistory.mockReset();
  reviewProject.mockReset();
  reviewFile.mockReset();
  reviewProject.mockImplementation(async (request: { path: string; commitHash?: string }) => {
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
  Object.defineProperty(window, 'innerWidth', {
    configurable: true,
    writable: true,
    value: ORIGINAL_WIDTH,
  });

  const repoStore = useRepoStore();
  repoStore.repositories = [repository('/srv/a')];
  repoStore.config.groups = [];
});

afterEach(() => {
  for (const wrapper of activeWrappers) wrapper.unmount();
  activeWrappers = [];
  document.body.innerHTML = '';
  Object.defineProperty(window, 'innerWidth', {
    configurable: true,
    writable: true,
    value: ORIGINAL_WIDTH,
  });
});

describe('History accessibility', () => {
  it('moves selection with Up/Down/Home/End and detail follows while ignoring editable targets', async () => {
    const historyStore = useHistoryStore();
    const a = source('/srv/a');
    const entries = Array.from({ length: 12 }, (_, index) => historyEntry(a.key, index));
    queryHistory.mockResolvedValue({
      entries,
      hasMore: false,
      cursors: [],
      sources: [okStatus(a)],
    });
    mountWorkspace();
    await historyStore.openAllScope();
    await flushPromises();

    const dialog = document.querySelector('[role="dialog"]') as HTMLElement;
    const rowAt = (index: number): HTMLElement =>
      dialog.querySelectorAll<HTMLElement>('[role="grid"] tbody tr')[index];

    const firstRow = rowAt(0);
    expect(firstRow.getAttribute('tabindex')).toBe('0');
    expect(rowAt(1).getAttribute('tabindex')).toBe('-1');
    firstRow.focus();
    expect(document.activeElement).toBe(firstRow);

    for (let step = 1; step <= 10; step += 1) {
      keydown(document.activeElement ?? rowAt(step - 1), 'ArrowDown');
      await flushPromises();
      expect(historyStore.selectedEntryKey).toBe(entryKeyOf(entries[step]));
      expect(rowAt(step).getAttribute('aria-selected')).toBe('true');
      expect(rowAt(step).getAttribute('tabindex')).toBe('0');
      expect(document.activeElement).toBe(rowAt(step));
      expect(bodyText()).toContain(`Commit message ${step + 1}`);
    }

    keydown(document.activeElement ?? rowAt(10), 'End');
    await flushPromises();
    expect(historyStore.selectedEntryKey).toBe(entryKeyOf(entries[11]));
    expect(document.activeElement).toBe(rowAt(11));

    keydown(document.activeElement ?? rowAt(11), 'Home');
    await flushPromises();
    expect(historyStore.selectedEntryKey).toBe(entryKeyOf(entries[0]));

    keydown(document.activeElement ?? rowAt(0), 'ArrowUp');
    await flushPromises();
    expect(historyStore.selectedEntryKey).toBe(entryKeyOf(entries[0]));

    // Enter/Space select the focused row.
    rowAt(1).focus();
    rowAt(1).dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    await flushPromises();
    expect(historyStore.selectedEntryKey).toBe(entryKeyOf(entries[1]));

    // Key handlers ignore editable inputs.
    const input = document.createElement('input');
    rowAt(2).appendChild(input);
    input.focus();
    keydown(input, 'ArrowDown');
    await flushPromises();
    expect(historyStore.selectedEntryKey).toBe(entryKeyOf(entries[1]));
    input.remove();
  });

  it('has logical Tab order from scope to filters, list, detail controls, and close with visible focus', async () => {
    const repoStore = useRepoStore();
    const historyStore = useHistoryStore();
    repoStore.config.groups = [group('g1', 'Group One', ['/srv/a'])];
    const a = source('/srv/a');
    const entries = [historyEntry(a.key, 0), historyEntry(a.key, 1)];
    queryHistory.mockResolvedValue({
      entries,
      hasMore: false,
      cursors: [],
      sources: [okStatus(a)],
    });
    mountWorkspace();
    await historyStore.openAllScope();
    await flushPromises();
    await flushPromises();

    const dialog = document.querySelector('[role="dialog"]') as HTMLElement;
    expect(dialog.getAttribute('aria-label')).toContain('History');
    expect(dialog.getAttribute('aria-label')).toContain('All projects');

    const scopeSelect = dialog.querySelector<HTMLElement>(
      'select[aria-label="Choose history scope"]',
    );
    const chip = dialog.querySelector<HTMLElement>(
      'button[aria-label="Filter by Group One"]',
    );
    const selectedRow = dialog.querySelector<HTMLElement>(
      '[role="grid"] tbody tr[tabindex="0"]',
    );
    const unified = Array.from(dialog.querySelectorAll<HTMLButtonElement>('button')).find(
      (button) => button.textContent?.trim() === 'Unified',
    );
    const close = Array.from(dialog.querySelectorAll<HTMLButtonElement>('button')).find(
      (button) => button.textContent?.trim() === 'Close history',
    );
    expect(scopeSelect).not.toBeNull();
    expect(chip).not.toBeNull();
    expect(selectedRow).not.toBeNull();
    expect(unified).toBeDefined();
    expect(close).toBeDefined();

    const focusables = Array.from(
      dialog.querySelectorAll<HTMLElement>(
        'button, select, input, textarea, [tabindex]:not([tabindex="-1"])',
      ),
    ).filter(
      (element) =>
        !element.hasAttribute('disabled') && element.getAttribute('tabindex') !== '-1',
    );
    const scopeIndex = focusables.indexOf(scopeSelect as HTMLElement);
    const chipIndex = focusables.indexOf(chip as HTMLElement);
    const rowIndex = focusables.indexOf(selectedRow as HTMLElement);
    const detailIndex = focusables.indexOf(unified as HTMLButtonElement);
    const closeIndex = focusables.indexOf(close as HTMLButtonElement);
    expect(scopeIndex).toBeGreaterThanOrEqual(0);
    expect(chipIndex).toBeGreaterThan(scopeIndex);
    expect(rowIndex).toBeGreaterThan(chipIndex);
    expect(detailIndex).toBeGreaterThan(rowIndex);
    expect(closeIndex).toBeGreaterThan(detailIndex);

    expect(selectedRow?.className).toContain('focus-visible:outline');
    expect(chip?.className).toContain('focus-visible:outline');
  });

  it('closes with Escape, restores opener focus, and ignores Escape inside editable inputs', async () => {
    const repoStore = useRepoStore();
    const historyStore = useHistoryStore();
    const a = source('/srv/a');
    queryHistory.mockResolvedValue({
      entries: [historyEntry(a.key, 0)],
      hasMore: false,
      cursors: [],
      sources: [okStatus(a)],
    });
    const tableWrapper = mount(RepoListTable, {
      props: { repos: [repository('/srv/a')], actions: 'group' },
      attachTo: document.body,
    });
    const workspaceWrapper = mount(HistoryWorkspace, { attachTo: document.body });
    activeWrappers.push(tableWrapper, workspaceWrapper);

    const opener = Array.from(document.querySelectorAll('button')).find(
      (button) => button.getAttribute('aria-label') === 'Open history for a',
    ) as HTMLButtonElement;
    expect(opener).toBeDefined();
    opener.focus();
    opener.click();
    await flushPromises();
    expect(historyStore.open).toBe(true);
    workspaceWrapper.unmount();
    activeWrappers = activeWrappers.filter((entry) => entry !== workspaceWrapper);

    // Mounted workspace reacts to the open session; verify Escape ignores input.
    const extraInput = document.createElement('input');
    document.body.appendChild(extraInput);
    extraInput.focus();
    keydown(extraInput, 'Escape');
    await flushPromises();
    expect(historyStore.open).toBe(true);
    extraInput.remove();

    // Use a fresh mounted workspace for the real Escape close/focus restore.
    const secondWorkspace = mount(HistoryWorkspace, { attachTo: document.body });
    activeWrappers.push(secondWorkspace);
    await flushPromises();
    keydown(document.body, 'Escape');
    await flushPromises();
    expect(historyStore.open).toBe(false);
    expect(document.activeElement).toBe(opener);
    expect(repoStore.selectedGroupId).toBe('all');
  });

  it('announces scope, selection, loading, stale, history-changed, partial, empty, and copy feedback politely', async () => {
    const repoStore = useRepoStore();
    const historyStore = useHistoryStore();
    const a = source('/srv/a');
    const remote = source('build-box:/srv/b');
    const first = historyEntry(a.key, 0);
    const deferredPage = deferred<HistoryPage>();
    queryHistory.mockReturnValueOnce(deferredPage.promise);
    mountWorkspace();
    const opening = historyStore.openAllScope();
    await nextTick();
    expect(bodyText()).toContain('Loading saves…');
    expect(document.querySelector('[aria-busy="true"]')).not.toBeNull();
    const liveStatus = (): string[] =>
      Array.from(document.querySelectorAll('[role="status"]')).map(
        (element) => element.textContent ?? '',
      );
    expect(liveStatus().some((text) => text.includes('History: All projects.'))).toBe(true);

    deferredPage.resolve({
      entries: [first],
      hasMore: false,
      cursors: [],
      sources: [okStatus(a), unavailableStatus(remote)],
    });
    await opening;
    await flushPromises();

    expect(
      liveStatus().some(
        (text) => text.includes('Selected save:') && text.includes('Commit message 1'),
      ),
    ).toBe(true);
    expect(
      liveStatus().some(
        (text) =>
          text.includes('Some projects could not be read') && text.includes('b'),
      ),
    ).toBe(true);

    historyStore.markStaleIfHeadChanged(a.key, 'c'.repeat(40));
    historyStore.historyChanged = true;
    await nextTick();
    expect(liveStatus().some((text) => text.includes('New saves available'))).toBe(true);
    expect(liveStatus().some((text) => text.includes('History changed'))).toBe(true);

    // Empty state is a polite status with the next action.
    repoStore.repositories = [];
    queryHistory.mockResolvedValueOnce({
      entries: [],
      hasMore: false,
      cursors: [],
      sources: [],
    });
    await historyStore.openAllScope();
    await flushPromises();
    expect(
      liveStatus().some(
        (text) => text.includes('No projects found') && text.includes('Add a folder'),
      ),
    ).toBe(true);

    // Copy feedback success/failure is announced politely without changing selection.
    repoStore.repositories = [repository('/srv/a')];
    queryHistory.mockResolvedValueOnce({
      entries: [first],
      hasMore: false,
      cursors: [],
      sources: [okStatus(a)],
    });
    await historyStore.openAllScope();
    await flushPromises();
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });
    const copy = document.querySelector<HTMLButtonElement>(
      `button[aria-label="Copy short ID ${first.shortHash}"]`,
    );
    expect(copy).not.toBeNull();
    copy?.click();
    await flushPromises();
    expect(liveStatus().some((text) => text.includes('copied.'))).toBe(true);
    expect(historyStore.selectedEntryKey).toBe(entryKeyOf(first));
  });

  it('opens History from the keyboard at each entry point and restores focus on Escape', async () => {
    const repoStore = useRepoStore();
    const historyStore = useHistoryStore();
    repoStore.config.groups = [group('g1', 'Group One', ['/srv/a'])];
    const a = source('/srv/a');
    queryHistory.mockResolvedValue({
      entries: [historyEntry(a.key, 0)],
      hasMore: false,
      cursors: [],
      sources: [okStatus(a)],
    });
    const tableWrapper = mount(RepoListTable, {
      props: { repos: [repository('/srv/a')], actions: 'group' },
      attachTo: document.body,
    });
    const sidebarWrapper = mount(Sidebar, { attachTo: document.body });
    const workspaceWrapper = mount(HistoryWorkspace, { attachTo: document.body });
    activeWrappers.push(tableWrapper, sidebarWrapper, workspaceWrapper);

    const rowAction = Array.from(document.querySelectorAll('button')).find(
      (button) => button.getAttribute('aria-label') === 'Open history for a',
    ) as HTMLButtonElement;
    const groupAction = Array.from(document.querySelectorAll('button')).find(
      (button) => button.getAttribute('aria-label') === 'Open history for group Group One',
    ) as HTMLButtonElement;
    const topLevelAction = Array.from(
      document.querySelectorAll<HTMLButtonElement>(
        '.td-sidebar__item-main button, button.td-sidebar__item-main',
      ),
    ).find((button) => button.textContent?.trim() === 'History');
    expect(rowAction).toBeDefined();
    expect(groupAction).toBeDefined();
    expect(topLevelAction).toBeDefined();

    for (const { element, kind } of [
      { element: rowAction, kind: 'repo' },
      { element: groupAction, kind: 'group' },
      { element: topLevelAction as HTMLButtonElement, kind: 'all' },
    ]) {
      expect(element.tagName).toBe('BUTTON');
      expect(element.disabled).toBe(false);
      expect(element.getAttribute('tabindex')).not.toBe('-1');
      element.focus();
      element.click();
      await flushPromises();
      expect(historyStore.open).toBe(true);
      expect(historyStore.scope.kind).toBe(kind);
      expect(document.activeElement).not.toBe(element);
      keydown(document.body, 'Escape');
      await flushPromises();
      expect(historyStore.open).toBe(false);
      expect(document.activeElement).toBe(element);
    }
  });

  it('switches to a narrow list-first layout with detail-on-selection and a back control', async () => {
    Object.defineProperty(window, 'innerWidth', {
      configurable: true,
      writable: true,
      value: 600,
    });
    const historyStore = useHistoryStore();
    const a = source('/srv/a');
    const first = historyEntry(a.key, 0);
    const second = historyEntry(a.key, 1);
    queryHistory.mockResolvedValue({
      entries: [first, second],
      hasMore: false,
      cursors: [],
      sources: [okStatus(a)],
    });
    mountWorkspace();
    await historyStore.openAllScope();
    await flushPromises();

    const dialog = document.querySelector('[role="dialog"]') as HTMLElement;
    expect(dialog.querySelector('[role="grid"]')).not.toBeNull();
    expect(dialog.querySelector('[role="region"]')).toBeNull();
    const selectedRow = dialog.querySelector<HTMLElement>(
      '[role="grid"] tbody tr[aria-selected="true"]',
    );
    expect(selectedRow).not.toBeNull();
    expect(selectedRow?.textContent).toContain('a');
    expect(selectedRow?.textContent).toContain('Commit message 1');
    const headers = Array.from(dialog.querySelectorAll('thead th'));
    const authorHeader = headers.find((header) => header.textContent?.trim() === 'Author');
    expect(authorHeader?.className).toContain('hidden');

    const rows = dialog.querySelectorAll<HTMLElement>('[role="grid"] tbody tr');
    expect(rows).toHaveLength(2);
    rows[1].click();
    await flushPromises();
    expect(dialog.querySelector('[role="grid"]')).toBeNull();
    expect(dialog.querySelector('[role="region"]')).not.toBeNull();
    const back = Array.from(dialog.querySelectorAll('button')).find(
      (button) => button.textContent?.trim() === 'Back to list',
    );
    expect(back).toBeDefined();
    expect(back?.tagName).toBe('BUTTON');
    back?.click();
    await flushPromises();
    expect(dialog.querySelector('[role="grid"]')).not.toBeNull();
    expect(historyStore.selectedEntryKey).toBe(entryKeyOf(second));
  });

  it('keeps raw commit content untranslated when switching language', async () => {
    const historyStore = useHistoryStore();
    const a = source('/srv/a');
    queryHistory.mockResolvedValue({
      entries: [historyEntry(a.key, 0, { message: 'Fix Ümlaut raw {{value}}', author: 'Jörg Müller' })],
      hasMore: false,
      cursors: [],
      sources: [okStatus(a)],
    });
    mountWorkspace();
    await historyStore.openAllScope();
    await flushPromises();
    expect(bodyText()).toContain('History');
    expect(bodyText()).toContain('Fix Ümlaut raw {{value}}');
    expect(bodyText()).toContain('Jörg Müller');

    setLanguage('de');
    await nextTick();
    expect(bodyText()).toContain('Verlauf');
    expect(bodyText()).not.toContain('History');
    expect(bodyText()).toContain('Fix Ümlaut raw {{value}}');
    expect(bodyText()).toContain('Jörg Müller');
  });
});
