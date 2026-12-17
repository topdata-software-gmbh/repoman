import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { language, setLanguage } from '../i18n';
import { de } from '../i18n/messages.de';
import { en } from '../i18n/messages.en';
import {
  copyShortHash,
  copyText,
  deriveHistoryDisplaySources,
  deriveHistoryEmptyState,
  deriveHistoryPartialNotice,
  displayCommitMessage,
  displayShortHash,
  entryKey,
  entryKeyOf,
  historyEndOfList,
  historyErrorLabelKey,
  historyScopeName,
  shortHash,
  formatExactTime,
  formatRelativeTime,
} from '../history';
import type {
  HistoryEntry,
  HistorySource,
  HistorySourceStatus,
  RepoGroup,
} from '../../types/domain';

function source(
  key: string,
  overrides: Partial<HistorySource> = {},
): HistorySource {
  const [maybeMachine, maybePath] = key.includes(':') ? key.split(':') : [null, key];
  const path = maybePath ?? key;
  const segments = path.split('/').filter(Boolean);
  return {
    key,
    name: segments[segments.length - 1] ?? path,
    parentName: segments.length >= 2 ? segments[segments.length - 2] : null,
    path,
    machine: maybeMachine,
    ...overrides,
  };
}

function status(
  sourceValue: HistorySource,
  state: HistorySourceStatus['state'] = 'ok',
  errorCode: string | null = null,
): HistorySourceStatus {
  return { source: sourceValue, state, errorCode };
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

const FIXED_TS = 1_700_000_000;

beforeEach(() => {
  setLanguage('en');
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('history formatting helpers', () => {
  it('formats relative time in English and German with a fixed clock', () => {
    const now = (FIXED_TS + 120) * 1000;
    const english = formatRelativeTime(FIXED_TS, now);
    setLanguage('de');
    const german = formatRelativeTime(FIXED_TS, now);

    expect(english).toBe('2 minutes ago');
    expect(german).toBe('vor 2 Minuten');
    expect(language.value).toBe('de');
  });

  it('formats exact timestamps in the active locale', () => {
    const english = formatExactTime(FIXED_TS);
    setLanguage('de');
    const german = formatExactTime(FIXED_TS);
    expect(english.length).toBeGreaterThan(0);
    expect(german.length).toBeGreaterThan(0);
    expect(english).not.toBe(german);
  });

  it('falls back to the first seven hash characters when no short hash is given', () => {
    expect(shortHash('abcdef1234567890', '')).toBe('abcdef1');
    expect(shortHash('abcdef1234567890', null)).toBe('abcdef1');
    expect(shortHash('abcdef1234567890', '  abc1234  ')).toBe('abc1234');
    expect(displayShortHash({ hash: 'abcdef1234567890', shortHash: '' })).toBe('abcdef1');
  });

  it('uses a localized placeholder for an empty subject and keeps raw text untouched', () => {
    expect(displayCommitMessage('raw {{subject}}')).toBe('raw {{subject}}');
    expect(displayCommitMessage('')).toBe('No description');
    setLanguage('de');
    expect(displayCommitMessage('   ')).toBe('Keine Beschreibung');
  });

  it('builds a stable entry key across pages and refreshes', () => {
    expect(entryKey('/srv/a', 'abc')).toBe('/srv/a\u0000abc');
    expect(entryKeyOf({ repoKey: '/srv/a', hash: 'abc' })).toBe('/srv/a\u0000abc');
    expect(entryKeyOf({ repoKey: '/srv/a', hash: 'abc' })).toBe(entryKey('/srv/a', 'abc'));
  });

  it('maps stable error codes to localized labels', () => {
    expect(historyErrorLabelKey('history-changed')).toBe('history.error.historyChanged');
    expect(historyErrorLabelKey('history-cursor-invalid')).toBe(
      'history.error.cursorInvalid',
    );
    expect(historyErrorLabelKey('machine-auth-required')).toBe(
      'machineState.reason.authRequired',
    );
    expect(historyErrorLabelKey('save-not-found')).toBe('history.error.saveNotFound');
    expect(historyErrorLabelKey('something-else')).toBe('history.error.generic');
  });
});

describe('history copy helpers', () => {
  it('copies through the clipboard when available', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal('navigator', { clipboard: { writeText } });
    const ok = await copyShortHash({ hash: 'abcdef1234', shortHash: 'abcdef1' });
    expect(ok).toBe(true);
    expect(writeText).toHaveBeenCalledWith('abcdef1');
  });

  it('falls back to execCommand when the clipboard rejects or is missing', async () => {
    const writeText = vi.fn().mockRejectedValue(new Error('denied'));
    vi.stubGlobal('navigator', { clipboard: { writeText } });
    const execCommand = vi.fn().mockReturnValue(true);
    Object.defineProperty(document, 'execCommand', {
      configurable: true,
      value: execCommand,
    });
    const ok = await copyText('abc1234');
    expect(ok).toBe(true);
    expect(execCommand).toHaveBeenCalledWith('copy');
  });

  it('reports a failed copy without throwing', async () => {
    vi.stubGlobal('navigator', { clipboard: { writeText: vi.fn().mockRejectedValue(new Error('no')) } });
    Object.defineProperty(document, 'execCommand', {
      configurable: true,
      value: vi.fn().mockReturnValue(false),
    });
    await expect(copyText('abc1234')).resolves.toBe(false);
  });
});

describe('repository display disambiguation', () => {
  it('keeps unique bare names and qualifies only colliding names', () => {
    const sources = [
      source('/srv/apps/alpha'),
      source('/srv/one/shop'),
      source('build-box:/srv/two/shop'),
      source('/home/user/plugin'),
      source('build-box:/home/user/plugin'),
    ];
    const display = new Map(
      deriveHistoryDisplaySources(sources).map((item) => [item.key, item]),
    );

    expect(display.get('/srv/apps/alpha')?.label).toBe('alpha');
    expect(display.get('/srv/apps/alpha')?.collides).toBe(false);
    expect(display.get('/srv/one/shop')?.label).toBe('shop · one');
    expect(display.get('build-box:/srv/two/shop')?.label).toBe('shop · two');
    expect(display.get('build-box:/srv/two/shop')?.showMachine).toBe(true);
    expect(display.get('/srv/one/shop')?.showMachine).toBe(false);

    // Parent folder collides: fall back to the machine label.
    expect(display.get('/home/user/plugin')?.label).toBe('plugin · This computer');
    expect(display.get('build-box:/home/user/plugin')?.label).toBe(
      'plugin · build-box',
    );
    expect(display.get('/home/user/plugin')?.collides).toBe(true);
  });

  it('never puts full paths in default labels and keeps path/machine in tooltips', () => {
    const sources = [
      source('/srv/a/plugin'),
      source('build-box:/srv/b/plugin'),
      source('build-box:/srv/unique-kit'),
    ];
    for (const item of deriveHistoryDisplaySources(sources)) {
      expect(item.label).not.toContain('/');
      expect(item.tooltip).toContain(item.key.includes(':') ? item.key.split(':')[1] : item.key);
      expect(item.tooltip).toContain(
        item.key.includes(':') ? 'build-box' : 'This computer',
      );
    }
  });

  it('keeps generic names separate across machines', () => {
    setLanguage('de');
    const display = new Map(
      deriveHistoryDisplaySources([
        source('/srv/a/api'),
        source('box-one:/srv/a/api'),
        source('box-two:/srv/a/api'),
      ]).map((item) => [item.key, item]),
    );
    expect(display.get('/srv/a/api')?.label).toBe('api · Dieser Computer');
    expect(display.get('box-one:/srv/a/api')?.label).toBe('api · box-one');
    expect(display.get('box-two:/srv/a/api')?.label).toBe('api · box-two');
    expect(display.get('/srv/a/api')?.label).not.toBe(
      display.get('box-one:/srv/a/api')?.label,
    );
  });
});

describe('empty, partial, and end-of-list state helpers', () => {
  const repoSource = source('/srv/a');
  const entry: HistoryEntry = {
    repoKey: '/srv/a',
    repoName: 'a',
    machine: null,
    hash: 'abcdef1234567890',
    shortHash: 'abcdef1',
    message: 'initial',
    author: 'A',
    timestamp: FIXED_TS,
    isMerge: false,
    isRoot: true,
  };

  it('returns no state while entries exist, loading, or a list error is shown', () => {
    expect(
      deriveHistoryEmptyState({
        scope: { kind: 'repo', repoKey: '/srv/a' },
        groupFilterIds: [],
        sources: [status(repoSource)],
        entries: [entry],
        catalogKeys: ['/srv/a'],
        groups: [],
      }),
    ).toBeNull();
    expect(
      deriveHistoryEmptyState({
        scope: { kind: 'repo', repoKey: '/srv/a' },
        groupFilterIds: [],
        sources: [],
        entries: [],
        catalogKeys: [],
        groups: [],
        loading: true,
      }),
    ).toBeNull();
    expect(
      deriveHistoryEmptyState({
        scope: { kind: 'repo', repoKey: '/srv/a' },
        groupFilterIds: [],
        sources: [],
        entries: [],
        catalogKeys: [],
        groups: [],
        listError: 'x',
      }),
    ).toBeNull();
  });

  it('derives every FR-019 empty state with a next action', () => {
    const noRepositories = deriveHistoryEmptyState({
      scope: { kind: 'all' },
      groupFilterIds: [],
      sources: [],
      entries: [],
      catalogKeys: [],
      groups: [],
    });
    expect(noRepositories?.kind).toBe('no-repositories');
    expect(noRepositories?.actionKey).toBe('history.empty.action.addFolder');

    const unborn = deriveHistoryEmptyState({
      scope: { kind: 'repo', repoKey: '/srv/a' },
      groupFilterIds: [],
      sources: [status(repoSource, 'empty')],
      entries: [],
      catalogKeys: ['/srv/a'],
      groups: [],
    });
    expect(unborn?.kind).toBe('unborn');
    expect(unborn?.titleKey).toBe('history.empty.unborn.title');

    const groupEmpty = deriveHistoryEmptyState({
      scope: { kind: 'group', groupId: 'g1' },
      groupFilterIds: [],
      sources: [],
      entries: [],
      catalogKeys: [],
      groups: [group('g1', 'Shops', [])],
    });
    expect(groupEmpty?.kind).toBe('group-empty');
    expect(groupEmpty?.params.group).toBe('Shops');

    const groupHasNoRepositories = deriveHistoryEmptyState({
      scope: { kind: 'all' },
      groupFilterIds: ['g1'],
      sources: [],
      entries: [],
      catalogKeys: ['/srv/a'],
      groups: [group('g1', 'Shops', ['/srv/elsewhere'])],
    });
    expect(groupHasNoRepositories?.kind).toBe('group-has-no-repositories');

    const filtered = deriveHistoryEmptyState({
      scope: { kind: 'all' },
      groupFilterIds: ['g1'],
      sources: [],
      entries: [],
      catalogKeys: ['/srv/a'],
      groups: [group('g1', 'Shops', ['/srv/a'])],
    });
    expect(filtered?.kind).toBe('filter-no-repositories');
    expect(filtered?.action).toBe('clear-filter');
    expect(filtered?.actionKey).toBe('history.empty.action.clearFilter');
  });

  it('distinguishes a single unavailable source from a healthy empty list', () => {
    const unavailable = deriveHistoryEmptyState({
      scope: { kind: 'repo', repoKey: '/srv/a' },
      groupFilterIds: [],
      sources: [status(repoSource, 'unavailable', 'not-a-repository')],
      entries: [],
      catalogKeys: ['/srv/a'],
      groups: [],
    });
    expect(unavailable?.kind).toBe('unavailable');
    expect(unavailable?.titleKey).toBe('history.unavailable.title');
    expect(unavailable?.params.name).toBe('a');
    expect(unavailable?.actionKey).toBe('history.empty.action.refresh');

    const healthy = deriveHistoryEmptyState({
      scope: { kind: 'repo', repoKey: '/srv/a' },
      groupFilterIds: [],
      sources: [status(repoSource, 'ok')],
      entries: [],
      catalogKeys: ['/srv/a'],
      groups: [],
    });
    expect(healthy?.kind).not.toBe('unavailable');
  });

  it('derives partial notice names from collision-aware display labels', () => {
    const local = source('/srv/a/api');
    const remote = source('build-box:/srv/b/api');
    const statuses = [
      status(local, 'ok'),
      status(remote, 'unavailable', 'machine-unreachable'),
    ];
    const display = new Map(
      deriveHistoryDisplaySources([local, remote]).map((item) => [item.key, item.label]),
    );
    const notice = deriveHistoryPartialNotice(statuses, display);
    expect(notice?.names).toEqual(['api · b']);
    expect(notice?.count).toBe(1);
    expect(notice?.titleKey).toBe('history.partial.title');
    expect(notice?.action).toBe('refresh');

    expect(deriveHistoryPartialNotice([status(local, 'ok')])).toBeNull();
  });

  it('derives end-of-list from hasMore and entry count', () => {
    expect(historyEndOfList(false, 1)).toBe(true);
    expect(historyEndOfList(true, 1)).toBe(false);
    expect(historyEndOfList(false, 0)).toBe(false);
  });
});

describe('history scope labels and i18n coverage', () => {
  it('names repo, group, and all scopes in plain language', () => {
    const groups = [group('g1', 'Shops', [])];
    expect(
      historyScopeName({ kind: 'repo', repoKey: 'build-box:/srv/a/alpha' }, groups, []),
    ).toBe('Project alpha');
    expect(historyScopeName({ kind: 'group', groupId: 'g1' }, groups, [])).toBe(
      'Group Shops',
    );
    expect(historyScopeName({ kind: 'all' }, groups, [])).toBe('All projects');
  });

  it('has non-empty DE/EN copy for every history key and identical key sets', () => {
    expect(Object.keys(de).sort()).toEqual(Object.keys(en).sort());
    const historyKeys = (Object.keys(en) as Array<keyof typeof en>).filter((key) =>
      key.startsWith('history.'),
    );
    expect(historyKeys.length).toBeGreaterThan(20);
    for (const key of historyKeys) {
      expect(String(en[key]).trim().length).toBeGreaterThan(0);
      expect(String(de[key]).trim().length).toBeGreaterThan(0);
    }
  });
});
