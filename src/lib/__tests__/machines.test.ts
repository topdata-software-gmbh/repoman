import { describe, expect, it } from 'vitest';
import {
  formatRepoKey,
  isRemoteKey,
  machineDisplayName,
  machineReasonActionKey,
  machineStateCopyKey,
  parseRepoKey,
  retryCountdown,
} from '../machines';

describe('parseRepoKey', () => {
  it('treats a bare absolute path as a local key', () => {
    expect(parseRepoKey('/srv/shops/shop-a')).toEqual({
      machine: null,
      path: '/srv/shops/shop-a',
    });
  });

  it('splits a remote key on the first colon', () => {
    expect(parseRepoKey('build-box:/srv/shops/shop-a')).toEqual({
      machine: 'build-box',
      path: '/srv/shops/shop-a',
    });
    expect(parseRepoKey('box:/srv/a:b')).toEqual({
      machine: 'box',
      path: '/srv/a:b',
    });
  });

  it('rejects empty, relative and unsupported keys', () => {
    for (const raw of ['', 'relative/path', 'box:relative', ':srv/x', 'box:', '/srv/a\nb', '/srv/a\0b']) {
      expect(parseRepoKey(raw)).toBeNull();
    }
  });
});

describe('formatRepoKey', () => {
  it('round-trips local and remote keys', () => {
    expect(formatRepoKey(null, '/srv/a')).toBe('/srv/a');
    expect(formatRepoKey('build-box', '/srv/a')).toBe('build-box:/srv/a');
  });
});

describe('isRemoteKey', () => {
  it('distinguishes local from remote', () => {
    expect(isRemoteKey('/srv/a')).toBe(false);
    expect(isRemoteKey('build-box:/srv/a')).toBe(true);
    expect(isRemoteKey('nonsense')).toBe(false);
  });
});

describe('machineDisplayName', () => {
  it('labels local rows "This computer"', () => {
    expect(machineDisplayName({ machine: null })).toBe('This computer');
    expect(machineDisplayName({ machine: null }, 'Dieser Computer')).toBe('Dieser Computer');
  });

  it('uses the machine name for remote rows', () => {
    expect(machineDisplayName({ machine: 'build-box' })).toBe('build-box');
  });
});

describe('machineStateCopyKey', () => {
  it('maps states and reasons to stable keys', () => {
    expect(machineStateCopyKey('upToDate')).toBe('machineState.upToDate');
    expect(machineStateCopyKey('needsLogin')).toBe('machineState.needsLogin');
    expect(machineStateCopyKey('outOfDate', 'unreachable')).toBe(
      'machineState.reason.unreachable',
    );
    expect(machineStateCopyKey('outOfDate', null)).toBe('machineState.outOfDate');
  });
});

describe('machineReasonActionKey', () => {
  it('always names a next action', () => {
    expect(machineReasonActionKey('authRequired')).toBe('machineState.action.signIn');
    expect(machineReasonActionKey('gitMissing')).toBe('machineState.action.installGit');
    expect(machineReasonActionKey('folderUnreadable')).toBe(
      'machineState.action.checkFolder',
    );
    expect(machineReasonActionKey(null)).toBe('machineState.action.check');
  });
});

describe('retryCountdown', () => {
  it('renders seconds then minutes and disappears when due', () => {
    expect(retryCountdown(10_000, 0)).toBe('10s');
    expect(retryCountdown(120_000, 0)).toBe('2min');
    expect(retryCountdown(5_000, 10_000)).toBe('');
    expect(retryCountdown(null)).toBe('');
  });
});
