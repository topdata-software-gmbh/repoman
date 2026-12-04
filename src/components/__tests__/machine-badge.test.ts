import { describe, expect, it } from 'vitest';
import { mount } from '@vue/test-utils';
import MachineBadge from '../MachineBadge.vue';
import { setLanguage } from '../../lib/i18n';
import type { GitRepoState, Repository } from '../../types/domain';

const state: GitRepoState = {
  currentBranch: 'main',
  isDetachedHead: false,
  headCommitHash: 'abc',
  headCommitMessage: 'Initial',
  isClean: true,
  aheadCount: 0,
  behindCount: 0,
  modifiedFiles: 0,
  untrackedFiles: 0,
  stagedFiles: 0,
  hasConflicts: false,
  operationState: 'idle',
  remotes: [],
};

function repo(overrides: Partial<Repository> = {}): Repository {
  return {
    id: 'r',
    name: 'demo',
    path: '/srv/demo',
    isAccessible: true,
    groupIds: [],
    kind: 'other',
    state,
    ...overrides,
  };
}

describe('MachineBadge', () => {
  it('labels local rows "This computer"', () => {
    setLanguage('en');
    const wrapper = mount(MachineBadge, { props: { repo: repo() } });
    expect(wrapper.text()).toContain('This computer');
  });

  it('shows the machine name and live state', () => {
    setLanguage('en');
    const wrapper = mount(MachineBadge, {
      props: {
        repo: repo({
          path: 'build-box:/srv/a',
          machine: 'build-box',
          machineId: 'm-1',
        }),
        machineState: {
          state: 'outOfDate',
          reason: 'unreachable',
          lastCheckedAt: 1,
          lastOkAt: null,
          nextRetryAt: null,
          checksSlowed: false,
        },
      },
    });
    expect(wrapper.text()).toContain('build-box');
    expect(wrapper.text()).toContain('Not reachable');
  });

  it('translates the state label into German', () => {
    setLanguage('de');
    const wrapper = mount(MachineBadge, {
      props: {
        machineName: 'build-box',
        machineState: {
          state: 'needsLogin',
          reason: 'authRequired',
          lastCheckedAt: null,
          lastOkAt: null,
          nextRetryAt: null,
          checksSlowed: false,
        },
      },
    });
    expect(wrapper.text()).toContain('Anmeldung nötig');
    setLanguage('en');
  });
});
