import type { MessageKey } from './i18n';
import type { MachineReason, MachineStateKind, Repository } from '../types/domain';

/** A parsed repository key (specs/006, data-model E4). */
export interface ParsedRepoKey {
  /** Machine name, or null for this computer. */
  machine: string | null;
  /** Absolute path on the owning machine. */
  path: string;
}

const UNSUPPORTED = /[\0\n\r]/;

/**
 * Parses a repository key: a bare absolute path locally, or `machine:path`.
 * Returns `null` for an unsupported shape (relative, empty, newline/NUL).
 */
export function parseRepoKey(raw: string): ParsedRepoKey | null {
  if (!raw || UNSUPPORTED.test(raw)) return null;

  if (raw.startsWith('/')) {
    return { machine: null, path: raw };
  }

  const split = raw.indexOf(':');
  if (split <= 0) return null;
  const machine = raw.slice(0, split);
  const path = raw.slice(split + 1);
  if (!machine || machine.startsWith('/') || !path.startsWith('/')) return null;
  return { machine, path };
}

export function formatRepoKey(machine: string | null | undefined, path: string): string {
  return machine ? `${machine}:${path}` : path;
}

export function isRemoteKey(raw: string): boolean {
  return parseRepoKey(raw)?.machine != null;
}

/** The machine label; local rows always read "This computer". */
export function machineDisplayName(
  repo: Pick<Repository, 'machine'> | { machine?: string | null },
  localLabel = 'This computer',
): string {
  const machine = repo.machine?.trim();
  return machine ? machine : localLabel;
}

/** Stable copy key for a machine badge. */
export function machineStateCopyKey(
  state: MachineStateKind,
  reason?: MachineReason | null,
): MessageKey {
  if (state === 'upToDate') return 'machineState.upToDate';
  if (state === 'needsLogin') return 'machineState.needsLogin';
  return reason ? (`machineState.reason.${reason}` as MessageKey) : 'machineState.outOfDate';
}

/** The next action for a failure reason, as a copy key. */
export function machineReasonActionKey(reason: MachineReason | null): MessageKey {
  switch (reason) {
    case 'authRequired':
    case 'hostKeyUnknown':
      return 'machineState.action.signIn';
    case 'gitMissing':
      return 'machineState.action.installGit';
    case 'folderUnreadable':
      return 'machineState.action.checkFolder';
    case 'timeout':
    case 'unreachable':
      return 'machineState.action.retry';
    default:
      return 'machineState.action.check';
  }
}

/** Formats a countdown for a retry timestamp; empty when already due. */
export function retryCountdown(
  nextRetryAt: number | null | undefined,
  now = Date.now(),
): string {
  if (!nextRetryAt) return '';
  const remaining = nextRetryAt - now;
  if (remaining <= 0) return '';
  const seconds = Math.ceil(remaining / 1000);
  if (seconds < 60) return `${seconds}s`;
  return `${Math.ceil(seconds / 60)}min`;
}
