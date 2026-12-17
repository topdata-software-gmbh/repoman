import { language, t, type MessageKey } from './i18n';
import type {
  HistoryEntry,
  HistoryScope,
  HistorySource,
  HistorySourceStatus,
  RepoGroup,
} from '../types/domain';

/** Active locale tag for date/time formatting. */
function historyLocale(): string {
  return language.value === 'de' ? 'de-DE' : 'en-GB';
}

/** Locale-aware relative time (uses the active DE/EN locale). */
export function formatRelativeTime(timestampSeconds: number, nowMs = Date.now()): string {
  const deltaSeconds = Math.round((timestampSeconds * 1000 - nowMs) / 1000);
  const absolute = Math.abs(deltaSeconds);
  let unitSeconds = 1;
  if (absolute >= 365 * 24 * 3600) {
    unitSeconds = 365 * 24 * 3600;
  } else if (absolute >= 30 * 24 * 3600) {
    unitSeconds = 30 * 24 * 3600;
  } else if (absolute >= 24 * 3600) {
    unitSeconds = 24 * 3600;
  } else if (absolute >= 3600) {
    unitSeconds = 3600;
  } else if (absolute >= 60) {
    unitSeconds = 60;
  }

  const raw = Math.round(deltaSeconds / unitSeconds);
  const value = Object.is(raw, -0) ? 0 : raw;
  const unit: Intl.RelativeTimeFormatUnit =
    unitSeconds === 1
      ? 'second'
      : unitSeconds === 60
        ? 'minute'
        : unitSeconds === 3600
          ? 'hour'
          : unitSeconds === 24 * 3600
            ? 'day'
            : unitSeconds === 30 * 24 * 3600
              ? 'month'
              : 'year';
  return new Intl.RelativeTimeFormat(historyLocale(), { numeric: 'auto' }).format(value, unit);
}

export const formatHistoryRelativeTime = formatRelativeTime;

/** Locale-aware exact date and time for hover/focus and accessible text. */
export function formatExactTime(timestampSeconds: number): string {
  return new Intl.DateTimeFormat(historyLocale(), {
    dateStyle: 'medium',
    timeStyle: 'short',
  }).format(new Date(timestampSeconds * 1000));
}

export const formatHistoryExactTime = formatExactTime;

/** Short hash with deterministic fallback to the first seven characters. */
export function shortHash(hash: string, provided?: string | null): string {
  const candidate = (provided ?? '').trim();
  return candidate.length > 0 ? candidate : hash.slice(0, 7);
}

export const shortHashFallback = shortHash;

export function displayShortHash(entry: Pick<HistoryEntry, 'hash' | 'shortHash'>): string {
  return shortHash(entry.hash, entry.shortHash);
}

/** Stable selection/cache key across pages and refreshes. */
export function entryKey(repoKey: string, hash: string): string {
  return `${repoKey}\0${hash}`;
}

export function entryKeyOf(entry: Pick<HistoryEntry, 'repoKey' | 'hash'>): string {
  return entryKey(entry.repoKey, entry.hash);
}

/** Raw subject when present, localized placeholder for an empty subject. */
export function displayCommitMessage(message: string): string {
  return message.trim().length > 0 ? message : t('history.emptySubject');
}

export function emptySubjectPlaceholder(): string {
  return t('history.emptySubject');
}

/** Copies text via the clipboard, falling back to a temporary selection. */
export async function copyText(text: string): Promise<boolean> {
  try {
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fall through to the selection fallback.
  }

  try {
    if (typeof document !== 'undefined' && document.body) {
      const textarea = document.createElement('textarea');
      textarea.value = text;
      textarea.setAttribute('readonly', '');
      textarea.style.position = 'fixed';
      textarea.style.top = '-1000px';
      textarea.style.opacity = '0';
      document.body.appendChild(textarea);
      textarea.focus();
      textarea.select();
      const ok =
        typeof document.execCommand === 'function' ? document.execCommand('copy') : false;
      textarea.remove();
      return ok;
    }
  } catch {
    // Copy failure is surfaced as feedback, never as an exception.
  }
  return false;
}

export function copyHash(text: string): Promise<boolean> {
  return copyText(text);
}

export function copyShortHash(entry: Pick<HistoryEntry, 'hash' | 'shortHash'>): Promise<boolean> {
  return copyText(displayShortHash(entry));
}

export function historyErrorLabelKey(code: string | null | undefined): MessageKey {
  const normalized = (code ?? '').trim().replace(/^Error:\s*/i, '').trim();
  switch (normalized) {
    case 'not-a-repository':
      return 'history.error.notRepository';
    case 'history-changed':
      return 'history.error.historyChanged';
    case 'history-timeout':
      return 'history.error.timeout';
    case 'machine-timeout':
      return 'machineState.reason.timeout';
    case 'machine-unreachable':
      return 'machineState.reason.unreachable';
    case 'machine-auth-required':
      return 'machineState.reason.authRequired';
    case 'machine-host-key-unknown':
      return 'machineState.reason.hostKeyUnknown';
    case 'machine-git-missing':
      return 'machineState.reason.gitMissing';
    case 'machine-folder-unreadable':
      return 'machineState.reason.folderUnreadable';
    case 'path-unsupported':
      return 'history.error.pathUnsupported';
    case 'group-not-found':
      return 'history.error.groupNotFound';
    case 'history-cursor-invalid':
      return 'history.error.cursorInvalid';
    case 'save-not-found':
      return 'history.error.saveNotFound';
    default:
      return 'history.error.generic';
  }
}

/** Presentation metadata for one resolved source (data-model E9). */
export interface HistoryDisplaySource {
  key: string;
  label: string;
  tooltip: string;
  showMachine: boolean;
  collides: boolean;
}

function machineLabelFor(source: HistorySource): string {
  return source.machine ?? t('machines.thisComputer');
}

export function deriveHistoryDisplaySources(sources: HistorySource[]): HistoryDisplaySource[] {
  const byName = new Map<string, HistorySource[]>();
  for (const source of sources) {
    const list = byName.get(source.name) ?? [];
    list.push(source);
    byName.set(source.name, list);
  }

  return sources.map((source) => {
    const siblings = byName.get(source.name) ?? [source];
    const collides = siblings.length > 1;
    let label = source.name;
    if (collides) {
      const parents = siblings.map((sibling) => sibling.parentName ?? '');
      const allHaveParent = parents.every((parent) => parent.trim().length > 0);
      const distinctParents = new Set(parents).size === siblings.length;
      if (allHaveParent && distinctParents) {
        label = t('history.source.withParent', {
          name: source.name,
          parent: source.parentName ?? '',
        });
      } else {
        label = t('history.source.withParent', {
          name: source.name,
          parent: machineLabelFor(source),
        });
      }
    }
    return {
      key: source.key,
      label,
      tooltip: t('history.source.tooltip', {
        path: source.path,
        machine: machineLabelFor(source),
      }),
      showMachine: Boolean(source.machine),
      collides,
    };
  });
}

export function historyDisplaySourceMap(
  sources: HistorySource[],
): Map<string, HistoryDisplaySource> {
  return new Map(
    deriveHistoryDisplaySources(sources).map((source) => [source.key, source]),
  );
}

/** Deterministic total order: timestamp DESC, hash ASC, repoKey ASC. */
export function entryOrderCompare(left: HistoryEntry, right: HistoryEntry): number {
  if (left.timestamp !== right.timestamp) return right.timestamp - left.timestamp;
  if (left.hash !== right.hash) return left.hash < right.hash ? -1 : 1;
  if (left.repoKey !== right.repoKey) return left.repoKey < right.repoKey ? -1 : 1;
  return 0;
}

export function historyEntriesInOrder(entries: HistoryEntry[]): boolean {
  for (let index = 1; index < entries.length; index += 1) {
    if (entryOrderCompare(entries[index - 1], entries[index]) > 0) return false;
  }
  return true;
}

export type HistoryEmptyStateKind =
  | 'no-repositories'
  | 'unborn'
  | 'group-empty'
  | 'group-has-no-repositories'
  | 'filter-no-repositories'
  | 'unavailable'
  | 'generic';

export type HistoryEmptyStateAction = 'add-folder' | 'clear-filter' | 'refresh' | 'close';

export interface HistoryEmptyState {
  kind: HistoryEmptyStateKind;
  titleKey: MessageKey;
  textKey: MessageKey;
  actionKey: MessageKey | null;
  action: HistoryEmptyStateAction | null;
  params: Record<string, string>;
}

export interface HistoryEmptyStateContext {
  scope: HistoryScope;
  groupFilterIds: string[];
  sources: Iterable<HistorySourceStatus> | Map<string, HistorySourceStatus>;
  entries: HistoryEntry[];
  catalogKeys: string[];
  groups: RepoGroup[];
  loading?: boolean;
  listError?: string | null;
  displayNameByKey?: Map<string, string> | Record<string, string>;
}

function sourceStatusList(
  sources: Iterable<HistorySourceStatus> | Map<string, HistorySourceStatus>,
): HistorySourceStatus[] {
  if (sources instanceof Map) return [...sources.values()];
  return [...sources];
}

function displayNameFor(
  source: HistorySource,
  displayNameByKey?: Map<string, string> | Record<string, string>,
): string {
  if (!displayNameByKey) return source.name;
  if (displayNameByKey instanceof Map) return displayNameByKey.get(source.key) ?? source.name;
  return displayNameByKey[source.key] ?? source.name;
}

export function deriveHistoryEmptyState(
  context: HistoryEmptyStateContext,
): HistoryEmptyState | null {
  if (context.loading || context.listError) return null;
  if (context.entries.length > 0) return null;

  const statuses = sourceStatusList(context.sources);
  const unavailable = statuses.filter((status) => status.state === 'unavailable');
  const available = statuses.filter((status) => status.state !== 'unavailable');
  const names = unavailable.map((status) =>
    displayNameFor(status.source, context.displayNameByKey),
  );

  if (context.scope.kind === 'repo') {
    if (unavailable.length > 0 && available.length === 0) {
      return {
        kind: 'unavailable',
        titleKey: 'history.unavailable.title',
        textKey: 'history.unavailable.text',
        actionKey: 'history.empty.action.refresh',
        action: 'refresh',
        params: { name: names[0] ?? context.scope.repoKey },
      };
    }
    if (
      statuses.length === 0 ||
      statuses.some((status) => status.state === 'empty') ||
      (available.length > 0 && available.every((status) => status.state === 'empty'))
    ) {
      return {
        kind: 'unborn',
        titleKey: 'history.empty.unborn.title',
        textKey: 'history.empty.unborn.text',
        actionKey: 'history.empty.action.refresh',
        action: 'refresh',
        params: {},
      };
    }
    return {
      kind: 'generic',
      titleKey: 'history.empty.generic.title',
      textKey: 'history.empty.generic.text',
      actionKey: 'history.empty.action.refresh',
      action: 'refresh',
      params: {},
    };
  }

  if (statuses.length > 0 && available.length === 0 && unavailable.length > 0) {
    return {
      kind: 'unavailable',
      titleKey: 'history.unavailable.title',
      textKey: 'history.partial.text',
      actionKey: 'history.empty.action.refresh',
      action: 'refresh',
      params: { names: names.join(', ') },
    };
  }

  if (
    statuses.length > 0 &&
    available.length > 0 &&
    available.every((status) => status.state === 'empty')
  ) {
    return {
      kind: 'unborn',
      titleKey: 'history.empty.unborn.title',
      textKey: 'history.empty.unborn.text',
      actionKey: 'history.empty.action.refresh',
      action: 'refresh',
      params: {},
    };
  }

  if (context.scope.kind === 'group') {
    const groupId = context.scope.groupId;
    const group = context.groups.find((candidate) => candidate.id === groupId);
    if (!group || group.repoPaths.length === 0) {
      return {
        kind: 'group-empty',
        titleKey: 'history.empty.groupEmpty.title',
        textKey: 'history.empty.groupEmpty.text',
        actionKey: 'history.empty.action.addFolder',
        action: 'add-folder',
        params: { group: group?.name ?? '' },
      };
    }
    return {
      kind: 'generic',
      titleKey: 'history.empty.generic.title',
      textKey: 'history.empty.generic.text',
      actionKey: 'history.empty.action.refresh',
      action: 'refresh',
      params: {},
    };
  }

  if (context.groupFilterIds.length === 0) {
    if (context.catalogKeys.length === 0) {
      return {
        kind: 'no-repositories',
        titleKey: 'history.empty.noRepositories.title',
        textKey: 'history.empty.noRepositories.text',
        actionKey: 'history.empty.action.addFolder',
        action: 'add-folder',
        params: {},
      };
    }
    return {
      kind: 'generic',
      titleKey: 'history.empty.generic.title',
      textKey: 'history.empty.generic.text',
      actionKey: 'history.empty.action.refresh',
      action: 'refresh',
      params: {},
    };
  }

  const catalog = new Set(context.catalogKeys);
  const selectedGroups = context.groupFilterIds
    .map((id) => context.groups.find((group) => group.id === id))
    .filter((group): group is RepoGroup => Boolean(group));
  const anyGroupHasWorkspaceRepo = selectedGroups.some((group) =>
    group.repoPaths.some((path) => catalog.has(path)),
  );
  if (selectedGroups.length > 0 && !anyGroupHasWorkspaceRepo) {
    return {
      kind: 'group-has-no-repositories',
      titleKey: 'history.empty.groupHasNoRepositories.title',
      textKey: 'history.empty.groupHasNoRepositories.text',
      actionKey: 'history.empty.action.refresh',
      action: 'refresh',
      params: {},
    };
  }

  return {
    kind: 'filter-no-repositories',
    titleKey: 'history.empty.filtered.title',
    textKey: 'history.empty.filtered.text',
    actionKey: 'history.empty.action.clearFilter',
    action: 'clear-filter',
    params: {},
  };
}

export interface HistoryPartialNotice {
  names: string[];
  count: number;
  titleKey: MessageKey;
  textKey: MessageKey;
  actionKey: MessageKey;
  action: 'refresh';
}

export function deriveHistoryPartialNotice(
  sources: Iterable<HistorySourceStatus> | Map<string, HistorySourceStatus>,
  displayNameByKey?: Map<string, string> | Record<string, string>,
): HistoryPartialNotice | null {
  const unavailable = sourceStatusList(sources).filter(
    (status) => status.state === 'unavailable',
  );
  if (unavailable.length === 0) return null;
  const names = [...new Set(
    unavailable.map((status) => displayNameFor(status.source, displayNameByKey)),
  )];
  return {
    names,
    count: unavailable.length,
    titleKey: 'history.partial.title',
    textKey: 'history.partial.text',
    actionKey: 'history.empty.action.refresh',
    action: 'refresh',
  };
}

export function historyEndOfList(hasMore: boolean, entryCount: number): boolean {
  return !hasMore && entryCount > 0;
}

export function historyRepoDisplayName(
  repoKey: string,
  sourceStatuses: Iterable<HistorySourceStatus> | Map<string, HistorySourceStatus> = [],
): string {
  const statuses =
    sourceStatuses instanceof Map ? [...sourceStatuses.values()] : [...sourceStatuses];
  const source = statuses.find((status) => status.source.key === repoKey)?.source;
  if (source) return source.name;
  const colon = repoKey.indexOf(':');
  const path = colon >= 0 ? repoKey.slice(colon + 1) : repoKey;
  const segments = path.split('/').filter((segment) => segment.length > 0);
  return segments[segments.length - 1] ?? repoKey;
}

export function historyScopeName(
  scope: HistoryScope,
  groups: RepoGroup[],
  sourceStatuses: Iterable<HistorySourceStatus> | Map<string, HistorySourceStatus> = [],
): string {
  switch (scope.kind) {
    case 'repo':
      return t('history.scope.repo', {
        name: historyRepoDisplayName(scope.repoKey, sourceStatuses),
      });
    case 'group': {
      const group = groups.find((candidate) => candidate.id === scope.groupId);
      return t('history.scope.group', {
        name: group?.name ?? t('history.scope.groupFallback'),
      });
    }
    default:
      return t('history.scope.all');
  }
}

/** True when the element is an editable input where global keys must not fire. */
export function isEditableHistoryTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  const tag = target.tagName.toLowerCase();
  if (tag === 'textarea' || tag === 'input') return true;
  return Boolean(target.closest('[contenteditable="true"]'));
}
