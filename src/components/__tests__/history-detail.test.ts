import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import HistoryDetailPane from '../history/HistoryDetailPane.vue';
import { useHistoryStore } from '../../stores/historyStore';
import { useRepoStore } from '../../stores/repoStore';
import { setLanguage } from '../../lib/i18n';
import {
  entryKeyOf,
  formatExactTime,
  formatRelativeTime,
} from '../../lib/history';
import type {
  DiffFileEntry,
  FilePreview,
  HistoryEntry,
  HistorySource,
  HistorySourceStatus,
  ProjectComparison,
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

function entry(overrides: Partial<HistoryEntry> = {}): HistoryEntry {
  return {
    repoKey: '/srv/a',
    repoName: 'a',
    machine: null,
    hash: 'abcdef1234567890',
    shortHash: 'abcdef1',
    message: 'Fix the header',
    author: 'Jörg Müller',
    timestamp: 1_700_000_000,
    isMerge: false,
    isRoot: false,
    ...overrides,
  };
}

function file(path: string, overrides: Partial<DiffFileEntry> = {}): DiffFileEntry {
  return {
    path,
    oldPath: null,
    status: 'modified',
    kind: 'text',
    whitespaceOnly: false,
    addedLines: 1,
    removedLines: 1,
    ...overrides,
  };
}

function comparison(
  files: DiffFileEntry[],
  state: ProjectComparison['state'] = 'ready',
  errorCode?: string,
): ProjectComparison {
  return {
    path: '/srv/a',
    name: 'a',
    mode: 'save',
    state,
    files: state === 'ready' ? files : [],
    summary: { fileCount: files.length, addedLines: 1, removedLines: 1 },
    saved: null,
    error: errorCode ? { code: errorCode } : null,
  };
}

function textPreview(path: string): FilePreview {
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
      rows: [{ kind: 'changed', oldNumber: 1, newNumber: 1, oldText: 'old line', newText: 'new line' }],
      truncated: false,
      truncationReason: null,
      raw: 'old line\nnew line\n',
      language: 'typescript',
    },
  };
}

function setup(selected: HistoryEntry | null) {
  const repoStore = useRepoStore();
  repoStore.repositories = [];
  repoStore.config.groups = [];
  const store = useHistoryStore();
  store.open = true;
  store.scope = { kind: 'repo', repoKey: '/srv/a' };
  const a = source('/srv/a');
  store.sources = new Map([[a.key, okStatus(a)]]);
  store.entries = selected ? [selected] : [];
  store.selectedEntryKey = selected ? entryKeyOf(selected) : null;
  return { store, repoStore };
}

beforeEach(() => {
  setActivePinia(createPinia());
  setLanguage('en');
  queryHistory.mockReset();
  reviewProject.mockReset();
  reviewFile.mockReset();
  document.body.innerHTML = '';
});

describe('HistoryDetailPane', () => {
  it('renders the commit header, region label, and merge/root explanations', async () => {
    const merge = entry({ isMerge: true, isRoot: true });
    const { store } = setup(merge);
    store.comparisons = new Map([
      [entryKeyOf(merge), comparison([file('a.ts')])],
    ]);
    store.selectedFileByEntry = new Map([[entryKeyOf(merge), 'a.ts']]);
    store.previews = new Map([[`${entryKeyOf(merge)}\0a.ts`, textPreview('a.ts')]]);

    const wrapper = mount(HistoryDetailPane);
    const region = wrapper.find('[role="region"]');
    expect(region.exists()).toBe(true);
    const label = region.attributes('aria-label') ?? '';
    expect(label).toContain('Fix the header');
    expect(label).toContain('a');
    expect(label).toContain('abcdef1');
    expect(label).toContain(formatExactTime(merge.timestamp));

    expect(wrapper.text()).toContain('Fix the header');
    expect(wrapper.text()).toContain('Jörg Müller');
    expect(wrapper.text()).toContain(formatRelativeTime(merge.timestamp));
    expect(wrapper.text()).toContain('abcdef1');
    expect(wrapper.text()).toContain('compared with the branch before the merge');
    expect(wrapper.text()).toContain('first save in this project');
    expect(wrapper.find('time').attributes('title')).toBe(
      formatExactTime(merge.timestamp),
    );
  });

  it('mounts shared ReviewContent, switches display modes, and selects files', async () => {
    const commit = entry();
    const { store } = setup(commit);
    const key = entryKeyOf(commit);
    store.comparisons = new Map([[key, comparison([file('a.ts'), file('b.ts')])]]);
    store.selectedFileByEntry = new Map([[key, 'a.ts']]);
    store.previews = new Map([[`${key}\0a.ts`, textPreview('a.ts')]]);
    reviewFile.mockResolvedValueOnce(textPreview('b.ts'));

    const wrapper = mount(HistoryDetailPane);
    expect(wrapper.text()).toContain('a.ts');
    expect(wrapper.text()).toContain('b.ts');
    expect(wrapper.text()).toContain('old line');
    expect(wrapper.text()).toContain('new line');

    const unified = wrapper.findAll('button').find((button) => button.text() === 'Unified');
    expect(unified).toBeDefined();
    await unified?.trigger('click');
    expect(store.displayMode).toBe('unified');

    const options = wrapper.findAll('[role="option"]');
    await options[1].trigger('click');
    await flushPromises();
    expect(store.selectedFileByEntry.get(key)).toBe('b.ts');
    expect(reviewFile).toHaveBeenCalledWith(
      expect.objectContaining({
        path: '/srv/a',
        mode: 'save',
        commitHash: commit.hash,
        filePath: 'b.ts',
      }),
    );
  });

  it('shows a loading state while the comparison request is in flight', () => {
    const commit = entry();
    const { store } = setup(commit);
    store.loadingDetail = true;
    const wrapper = mount(HistoryDetailPane);
    expect(wrapper.text()).toContain('Reading changes…');
    expect(wrapper.find('[role="status"]').exists()).toBe(true);
    expect(wrapper.attributes('aria-busy')).toBe('true');
  });

  it('uses the history-specific empty-commit slot copy and keeps unavailable commits explainable', async () => {
    const commit = entry();
    const { store } = setup(commit);
    const key = entryKeyOf(commit);
    store.comparisons = new Map([[key, comparison([], 'empty')]]);
    const empty = mount(HistoryDetailPane);
    expect(empty.text()).toContain('No files changed');
    expect(empty.text()).toContain('This save does not contain file changes.');
    expect(empty.text()).not.toContain('No unsaved changes');
    // The commit header stays visible while the detail shows the empty state.
    expect(empty.text()).toContain('Fix the header');

    store.comparisons = new Map([[key, comparison([], 'unavailable', 'save-not-found')]]);
    const unavailable = mount(HistoryDetailPane);
    expect(unavailable.text()).toContain('This saved state is no longer available');
    expect(unavailable.text()).toContain('Choose another entry');
    expect(unavailable.text()).toContain('Fix the header');
  });

  it('shows the empty-selection state when no entry is selected', () => {
    setup(null);
    const wrapper = mount(HistoryDetailPane);
    expect(wrapper.text()).toContain('Choose a save to see its changes');
    expect(wrapper.text()).toContain('Select a save on the left');
    expect(wrapper.find('[role="status"]').exists()).toBe(true);
  });
});
