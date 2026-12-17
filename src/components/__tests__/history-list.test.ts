import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import HistoryList from '../history/HistoryList.vue';
import { useHistoryStore } from '../../stores/historyStore';
import { useRepoStore } from '../../stores/repoStore';
import { setLanguage } from '../../lib/i18n';
import {
  entryKeyOf,
  formatExactTime,
  formatRelativeTime,
} from '../../lib/history';
import type {
  HistoryEntry,
  HistorySource,
  HistorySourceStatus,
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
    message: `Message ${hash.slice(0, 4)}`,
    author: `Author ${hash.slice(0, 4)}`,
    timestamp,
    isMerge: false,
    isRoot: false,
    ...overrides,
  };
}

function repoRow(path: string): Repository {
  return {
    id: path,
    name: source(path).name,
    path,
    isAccessible: true,
    state: {
      currentBranch: 'main',
      isDetachedHead: false,
      headCommitHash: '',
      headCommitMessage: '',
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
    machine: null,
    machineId: null,
    stateToken: '',
  };
}

function mountList() {
  const repoStore = useRepoStoreForTest();
  const store = useHistoryStore();
  store.open = true;
  store.scope = { kind: 'repo', repoKey: '/srv/a' };
  store.catalogKeys = ['/srv/a'];
  const a = source('/srv/a');
  const now = Math.floor(Date.now() / 1000);
  const first = entry('/srv/a', 'abcdef1234567890', now - 120, {
    message: 'Fix the header',
    author: 'Jörg Müller',
    isMerge: false,
  });
  const second = entry('/srv/a', 'bcdef121234567890', now - 3600, {
    message: '',
    author: 'Second Author',
    shortHash: '',
    isMerge: true,
  });
  store.sources = new Map([[a.key, okStatus(a)]]);
  store.entries = [first, second];
  store.selectedEntryKey = entryKeyOf(first);
  store.loadingList = false;
  return { repoStore, store, first, second };
}

function useRepoStoreForTest() {
  const repoStore = useRepoStore();
  repoStore.repositories = [repoRow('/srv/a')];
  repoStore.config.groups = [];
  return repoStore;
}

beforeEach(() => {
  setActivePinia(createPinia());
  setLanguage('en');
  queryHistory.mockReset();
  reviewProject.mockReset();
  reviewFile.mockReset();
  reviewProject.mockResolvedValue({
    path: '/srv/a',
    name: 'a',
    mode: 'save',
    state: 'ready',
    files: [],
    summary: { fileCount: 0, addedLines: 0, removedLines: 0 },
    saved: null,
    error: null,
  });
  reviewFile.mockRejectedValue(new Error('not used'));
  document.body.innerHTML = '';
});

describe('HistoryList', () => {
  it('renders a flat newest-first single-repo table with raw content and merge mark', async () => {
    const { store, first, second } = mountList();
    const wrapper = mount(HistoryList);

    const rows = wrapper.findAll('tbody tr');
    expect(rows).toHaveLength(2);
    expect(wrapper.find('table').attributes('role')).toBe('grid');
    expect(wrapper.find('caption').text()).toContain('Saves in');

    // Repository column is hidden in single-repository scope.
    const headers = wrapper.find('thead').text();
    expect(headers).not.toContain('Project');
    expect(headers).toContain('Save');
    expect(headers).toContain('Author');
    expect(headers).toContain('When');
    expect(headers).toContain('Short ID');

    expect(rows[0].text()).toContain('Fix the header');
    expect(rows[0].text()).toContain('Jörg Müller');
    expect(rows[0].text()).toContain(formatRelativeTime(first.timestamp));
    expect(rows[0].text()).toContain('abcdef1');
    expect(rows[0].find('time').attributes('title')).toBe(
      formatExactTime(first.timestamp),
    );
    expect(rows[0].text()).not.toContain('Merge');

    // Empty subject gets a localized placeholder; missing short hash falls back.
    expect(rows[1].text()).toContain('No description');
    expect(rows[1].text()).toContain('Merge');
    expect(rows[1].text()).toContain('bcdef12');
    expect(rows[1].find('time').attributes('title')).toBe(
      formatExactTime(second.timestamp),
    );

    expect(rows[0].attributes('aria-selected')).toBe('true');
    expect(rows[0].attributes('tabindex')).toBe('0');
    expect(rows[1].attributes('aria-selected')).toBe('false');
    expect(rows[1].attributes('tabindex')).toBe('-1');
    expect(rows[0].attributes('aria-label')).toContain('Fix the header');
    expect(rows[0].attributes('aria-label')).toContain('Jörg Müller');
    expect(rows[0].attributes('aria-label')).toContain('abcdef1');
    expect(rows[1].attributes('aria-label')).toContain('Merge');

    await rows[1].trigger('click');
    await flushPromises();
    expect(store.selectedEntryKey).toBe(entryKeyOf(second));
    expect(wrapper.findAll('tbody tr')[1].attributes('aria-selected')).toBe('true');
    expect(wrapper.findAll('tbody tr')[1].attributes('tabindex')).toBe('0');
  });

  it('shows the repository column in multi-repo scope and keeps the default label path-free', async () => {
    const { store, first, second } = mountList();
    store.scope = { kind: 'group', groupId: 'g1' };
    const remote = source('build-box:/srv/b');
    store.sources = new Map([
      ['/srv/a', okStatus(source('/srv/a'))],
      [remote.key, okStatus(remote)],
    ]);
    const remoteEntry = entry(remote.key, 'cdef1234567890', first.timestamp - 10, {
      message: 'Remote save',
    });
    store.entries = [first, remoteEntry, second];
    store.selectedEntryKey = entryKeyOf(first);
    const wrapper = mount(HistoryList);

    expect(wrapper.find('thead').text()).toContain('Project');
    const rows = wrapper.findAll('tbody tr');
    expect(rows[0].text()).toContain('a');
    expect(rows[1].text()).toContain('b');
    expect(rows[1].text()).toContain('build-box');
    expect(rows[0].text()).not.toContain('build-box');
    expect(wrapper.text()).not.toContain('/srv/a');
    expect(wrapper.text()).not.toContain('/srv/b');
  });

  it('copies the short hash with live success and failure feedback without changing selection', async () => {
    const { first, second } = mountList();
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });
    const wrapper = mount(HistoryList);
    const copyButton = wrapper.find(
      `button[aria-label="Copy short ID ${first.shortHash}"]`,
    );
    expect(copyButton.exists()).toBe(true);
    await copyButton.trigger('click');
    await flushPromises();
    expect(writeText).toHaveBeenCalledWith(first.shortHash);
    expect(wrapper.text()).toContain(`Short ID ${first.shortHash} copied.`);

    writeText.mockRejectedValueOnce(new Error('denied'));
    Object.defineProperty(document, 'execCommand', {
      configurable: true,
      value: vi.fn().mockReturnValue(false),
    });
    await wrapper
      .find(`button[aria-label="Copy short ID ${second.hash.slice(0, 7)}"]`)
      .trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('The short ID could not be copied.');
  });

  it('has table row labels that expose full text and keeps full text in titles', () => {
    const { store, first } = mountList();
    store.entries = [{ ...first, message: 'A very long commit subject that is truncated visually' }];
    store.selectedEntryKey = entryKeyOf(first);
    const wrapper = mount(HistoryList);
    const row = wrapper.find('tbody tr');
    expect(row.find('[title="A very long commit subject that is truncated visually"]').exists()).toBe(
      true,
    );
    expect(row.find('[title="Jörg Müller"]').exists()).toBe(true);
    expect(row.find('time').attributes('title')).toBe(formatExactTime(first.timestamp));
  });
});
