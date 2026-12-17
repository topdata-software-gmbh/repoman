import type {
  ActionGuard,
  AppConfig,
  BranchInfo,
  CommitGenEvent,
  FileChange,
  FilePreview,
  GitStepEvent,
  GroupActionResult,
  HistoryPage,
  HistoryRequest,
  Machine,
  MachineRemovalReport,
  MachineStateEvent,
  OnboardingState,
  OperationResult,
  ProjectComparison,
  RepoGroup,
  ReposRefreshedEvent,
  Repository,
  ReviewFileRequest,
  ReviewProjectRequest,
  ScanPath,
  ScanProgressEvent,
} from '../types/domain';

export const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
export const backendMode: 'desktop' | 'web' = isTauri ? 'desktop' : 'web';

const TOKEN_STORAGE_KEY = 'repoman.web-token';

function captureWebToken(): void {
  if (isTauri || typeof window === 'undefined') return;

  const url = new URL(window.location.href);
  const token = url.searchParams.get('token');
  if (!token) return;

  try {
    window.sessionStorage.setItem(TOKEN_STORAGE_KEY, token);
  } catch {
    // Session storage can be unavailable in hardened browser profiles.
  }

  url.searchParams.delete('token');
  window.history.replaceState({}, '', `${url.pathname}${url.search}${url.hash}`);
}

captureWebToken();

export function getWebToken(): string | null {
  try {
    return window.sessionStorage.getItem(TOKEN_STORAGE_KEY);
  } catch {
    return null;
  }
}

export function setWebToken(token: string): void {
  try {
    if (token) {
      window.sessionStorage.setItem(TOKEN_STORAGE_KEY, token);
    } else {
      window.sessionStorage.removeItem(TOKEN_STORAGE_KEY);
    }
  } catch {
    // Ignore storage failures; requests will be rejected by the server.
  }
}

async function tauriInvoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<T>(command, args);
}

async function httpRequest<T>(method: string, path: string, body?: unknown): Promise<T> {
  const token = getWebToken();
  const response = await fetch(path, {
    method,
    headers: {
      'Content-Type': 'application/json',
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });

  if (!response.ok) {
    const message = (await response.text()).trim();
    throw new Error(message || `${response.status} ${response.statusText}`);
  }

  return (await response.json()) as T;
}

function request<T>(
  tauriCommand: string,
  tauriArgs: Record<string, unknown>,
  method: string,
  path: string,
  body?: unknown,
): Promise<T> {
  return isTauri
    ? tauriInvoke<T>(tauriCommand, tauriArgs)
    : httpRequest<T>(method, path, body);
}

export const backend = {
  getConfig(): Promise<AppConfig> {
    return request<AppConfig>('get_config', {}, 'GET', '/api/config');
  },

  addScanPath(scanPath: ScanPath): Promise<AppConfig> {
    return request<AppConfig>(
      'add_scan_path',
      { scanPath },
      'POST',
      '/api/scan-paths',
      scanPath,
    );
  },

  removeScanPath(id: string): Promise<AppConfig> {
    return request<AppConfig>(
      'remove_scan_path',
      { id },
      'DELETE',
      `/api/scan-paths/${encodeURIComponent(id)}`,
    );
  },

  saveRepoGroup(group: RepoGroup): Promise<AppConfig> {
    return request<AppConfig>('save_repo_group', { group }, 'POST', '/api/groups', group);
  },

  deleteRepoGroup(groupId: string): Promise<AppConfig> {
    return request<AppConfig>(
      'delete_repo_group',
      { groupId },
      'DELETE',
      `/api/groups/${encodeURIComponent(groupId)}`,
    );
  },

  saveOnboardingState(onboarding: OnboardingState): Promise<AppConfig> {
    return request<AppConfig>(
      'save_onboarding_state',
      { onboarding },
      'POST',
      '/api/onboarding',
      onboarding,
    );
  },

  discoverRepositories(paths: string[], maxDepth: number): Promise<Repository[]> {
    return request<Repository[]>(
      'discover_repositories',
      { paths, maxDepth },
      'POST',
      '/api/repositories/discover',
      { paths, maxDepth },
    );
  },

  refreshRepository(path: string, groupIds: string[]): Promise<Repository> {
    return request<Repository>(
      'refresh_repository',
      { path, groupIds },
      'POST',
      '/api/repositories/refresh',
      { path, groupIds },
    );
  },

  listRepoChanges(path: string): Promise<FileChange[]> {
    return request<FileChange[]>(
      'list_repo_changes',
      { path },
      'POST',
      '/api/repositories/changes',
      { path },
    );
  },

  queryHistory(payload: HistoryRequest): Promise<HistoryPage> {
    return request<HistoryPage>(
      'query_history',
      { request: payload },
      'POST',
      '/api/repositories/history',
      payload,
    );
  },

  reviewProject(payload: ReviewProjectRequest): Promise<ProjectComparison> {
    return request<ProjectComparison>(
      'review_project',
      { ...payload },
      'POST',
      '/api/repositories/review',
      payload,
    );
  },

  reviewFile(payload: ReviewFileRequest): Promise<FilePreview> {
    return request<FilePreview>(
      'review_file',
      { ...payload },
      'POST',
      '/api/repositories/review-file',
      payload,
    );
  },

  commitRepoChanges(
    path: string,
    message: string,
    expectedStateToken?: string | null,
  ): Promise<OperationResult> {
    const payload = expectedStateToken
      ? { path, message, expectedStateToken }
      : { path, message };
    return request<OperationResult>(
      'commit_repo_changes',
      payload,
      'POST',
      '/api/repositories/commit',
      payload,
    );
  },

  executeGroupAction(
    repoPaths: string[],
    action: string,
    concurrencyLimit: number,
    guards: ActionGuard[] = [],
  ): Promise<GroupActionResult> {
    const payload = { repoPaths, action, concurrencyLimit, guards };
    return request<GroupActionResult>(
      'execute_group_action',
      payload,
      'POST',
      '/api/repositories/actions',
      payload,
    );
  },

  switchGroupBranch(
    repoPaths: string[],
    branch: string,
    autoStash: boolean,
    guards: ActionGuard[] = [],
  ): Promise<GroupActionResult> {
    const payload = { repoPaths, branch, autoStash, guards };
    return request<GroupActionResult>(
      'switch_group_branch',
      payload,
      'POST',
      '/api/repositories/switch-branch',
      payload,
    );
  },

  generateCommitMessages(repoPaths: string[], runId?: string): Promise<string> {
    const payload = runId ? { repoPaths, runId } : { repoPaths };
    return request<{ runId: string }>(
      'generate_commit_messages',
      payload,
      'POST',
      '/api/repositories/generate-commit-messages',
      payload,
    ).then((response) => response.runId);
  },

  listGroupBranches(repoPaths: string[]): Promise<BranchInfo[]> {
    return request<BranchInfo[]>(
      'list_group_branches',
      { repoPaths },
      'POST',
      '/api/branches',
      { repoPaths },
    );
  },

  // --- Remote machines (specs/006) ---

  getMachines(): Promise<Machine[]> {
    return request<Machine[]>('get_machines', {}, 'GET', '/api/machines');
  },

  addMachine(
    name: string,
    target: string,
    connectCommand: string | null,
  ): Promise<AppConfig> {
    return request<AppConfig>(
      'add_machine',
      { name, target, connectCommand },
      'POST',
      '/api/machines',
      { name, target, connectCommand },
    );
  },

  updateMachine(
    id: string,
    name: string,
    target: string,
    connectCommand: string | null,
  ): Promise<AppConfig> {
    return request<AppConfig>(
      'update_machine',
      { id, name, target, connectCommand },
      'PUT',
      `/api/machines/${encodeURIComponent(id)}`,
      { name, target, connectCommand },
    );
  },

  removeMachine(id: string): Promise<{ config: AppConfig; report: MachineRemovalReport }> {
    return request<{ config: AppConfig; report: MachineRemovalReport }>(
      'remove_machine',
      { id },
      'DELETE',
      `/api/machines/${encodeURIComponent(id)}`,
    );
  },

  checkMachine(id: string): Promise<MachineStateEvent> {
    return request<MachineStateEvent>(
      'check_machine',
      { id },
      'POST',
      `/api/machines/${encodeURIComponent(id)}/check`,
    );
  },

  discoverMachineRepositories(machineId: string, maxDepth: number): Promise<Repository[]> {
    return request<Repository[]>(
      'discover_machine_repositories',
      { machineId, maxDepth },
      'POST',
      `/api/machines/${encodeURIComponent(machineId)}/discover`,
      { maxDepth },
    );
  },

  listRepositories(): Promise<Repository[]> {
    return request<Repository[]>('list_repositories', {}, 'GET', '/api/repositories');
  },

  setVisibility(payload: {
    clientId: string;
    appVisible: boolean;
    visibleRepoKeys: string[];
    openRepoKey: string | null;
  }): Promise<void> {
    return request<void>(
      'set_visibility',
      { ...payload },
      'POST',
      '/api/visibility',
      payload,
    );
  },
};

export interface AppEventHandlers {
  onRepoChanged?: (path: string) => void;
  onGitStep?: (step: GitStepEvent) => void;
  onScanProgress?: (event: ScanProgressEvent) => void;
  onCommitGen?: (event: CommitGenEvent) => void;
  onReposRefreshed?: (event: ReposRefreshedEvent) => void;
  onMachineState?: (event: MachineStateEvent) => void;
}

export async function subscribeToEvents(handlers: AppEventHandlers): Promise<() => void> {
  if (isTauri) {
    const { listen } = await import('@tauri-apps/api/event');
    const unlisten = await Promise.all([
      listen<string>('repo:fs-changed', (event) => handlers.onRepoChanged?.(event.payload)),
      listen<GitStepEvent>('git:step', (event) => handlers.onGitStep?.(event.payload)),
      listen<ScanProgressEvent>('scan:progress', (event) =>
        handlers.onScanProgress?.(event.payload),
      ),
      listen<CommitGenEvent>('commitgen:repo', (event) => handlers.onCommitGen?.(event.payload)),
      listen<ReposRefreshedEvent>('repos:refreshed', (event) =>
        handlers.onReposRefreshed?.(event.payload),
      ),
      listen<MachineStateEvent>('machine:state', (event) =>
        handlers.onMachineState?.(event.payload),
      ),
    ]);
    return () => unlisten.forEach((stop) => stop());
  }

  const token = getWebToken();
  const url = new URL('/api/events', window.location.href);
  if (token) url.searchParams.set('token', token);

  const source = new EventSource(url);
  const repoHandler = (event: Event) => {
    handlers.onRepoChanged?.((event as MessageEvent<string>).data);
  };
  const jsonHandler =
    <T>(handler?: (payload: T) => void) =>
    (event: Event) => {
      try {
        handler?.(JSON.parse((event as MessageEvent<string>).data) as T);
      } catch {
        // A malformed frame must never break the live view.
      }
    };
  const stepHandler = jsonHandler<GitStepEvent>((payload) => handlers.onGitStep?.(payload));
  const scanHandler = jsonHandler<ScanProgressEvent>((payload) =>
    handlers.onScanProgress?.(payload),
  );
  const commitGenHandler = jsonHandler<CommitGenEvent>((payload) =>
    handlers.onCommitGen?.(payload),
  );
  const refreshedHandler = jsonHandler<ReposRefreshedEvent>((payload) =>
    handlers.onReposRefreshed?.(payload),
  );
  const machineStateHandler = jsonHandler<MachineStateEvent>((payload) =>
    handlers.onMachineState?.(payload),
  );
  source.addEventListener('repo-fs-changed', repoHandler as EventListener);
  source.addEventListener('git-step', stepHandler as EventListener);
  source.addEventListener('scan-progress', scanHandler as EventListener);
  source.addEventListener('commitgen-repo', commitGenHandler as EventListener);
  source.addEventListener('repos-refreshed', refreshedHandler as EventListener);
  source.addEventListener('machine-state', machineStateHandler as EventListener);

  return () => source.close();
}
