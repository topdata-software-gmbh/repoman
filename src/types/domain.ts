export interface ScanPath {
  id: string;
  path: string;
  maxDepth: number;
  enabled: boolean;
  excludePatterns: string[];
  /** `null`/omitted = this computer (specs/006, data-model E5). */
  machineId?: string | null;
}

// --- Remote machines (specs/006-remote-machines, data-model E1–E9) ---

export type MachineStateKind = 'upToDate' | 'outOfDate' | 'needsLogin';
export type MachineReason =
  | 'unreachable'
  | 'timeout'
  | 'authRequired'
  | 'hostKeyUnknown'
  | 'gitMissing'
  | 'folderUnreadable'
  | 'neverChecked';

export interface CachedRepository {
  path: string;
  name: string;
  kind: RepoKind;
  discoveredAt: number;
}

export interface Machine {
  id: string;
  name: string;
  target: string;
  connectCommand: string | null;
  repositories: CachedRepository[];
  lastState: MachineStateKind;
  lastCheckedAt: number | null;
  lastOkAt: number | null;
  lastReason: MachineReason | null;
  createdAt: number;
}

export interface MachineState {
  state: MachineStateKind;
  reason: MachineReason | null;
  lastCheckedAt: number | null;
  lastOkAt: number | null;
  nextRetryAt: number | null;
  checksSlowed: boolean;
}

export interface RepoStatusUpdate {
  key: string;
  isAccessible: boolean;
  state: GitRepoState;
  stateToken: string;
  contentToken?: string | null;
}

export interface ReposRefreshedEvent {
  machineId: string | null;
  machineName: string | null;
  at: number;
  updates: RepoStatusUpdate[];
}

export interface MachineStateEvent {
  machineId: string;
  name: string;
  state: MachineStateKind;
  reason: MachineReason | null;
  lastCheckedAt: number | null;
  lastOkAt: number | null;
  nextRetryAt: number | null;
  checksSlowed: boolean;
}

export interface AffectedGroup {
  id: string;
  name: string;
  removedRepoPaths: string[];
}

export interface MachineRemovalReport {
  machineName: string;
  removedRepositories: number;
  removedScanPaths: number;
  affectedGroups: AffectedGroup[];
}

export interface ActionGuard {
  repoKey: string;
  stateToken: string;
}

export interface RefusedRepo {
  repoPath: string;
  reason: string;
}

export interface GroupActionResult {
  results: OperationResult[];
  refused: RefusedRepo[];
}

export interface RemoteInfo {
  name: string;
  url: string;
}

export type OperationState = 'idle' | 'merging' | 'rebasing' | 'cherry-picking';

export type RepoKind = 'theme' | 'plugin' | 'other';
export type GroupingStyle = 'topLevel' | 'single';

export interface OnboardingState {
  completed: boolean;
  started: boolean;
  currentStep: number;
  scanPath: string | null;
  ownerNames: string[];
  groupingStyle: GroupingStyle;
  selectedRepoPaths: string[];
}

export interface GitRepoState {
  currentBranch: string;
  isDetachedHead: boolean;
  headCommitHash: string;
  headCommitMessage: string;
  isClean: boolean;
  aheadCount: number;
  behindCount: number;
  modifiedFiles: number;
  untrackedFiles: number;
  stagedFiles: number;
  hasConflicts: boolean;
  operationState: OperationState;
  remotes: RemoteInfo[];
}

export interface Repository {
  id: string;
  name: string;
  path: string;
  isAccessible: boolean;
  state: GitRepoState;
  groupIds: string[];
  kind: RepoKind;
  /** Machine display name; absent/null = this computer. */
  machine?: string | null;
  machineId?: string | null;
  /** Guard token; empty before the first successful check. */
  stateToken?: string;
}

export interface GroupSettings {
  syncBranching: boolean;
  autoStashOnSwitch: boolean;
  defaultBaseBranch: string;
}

export interface RepoGroup {
  id: string;
  name: string;
  color: string;
  repoPaths: string[];
  settings: GroupSettings;
}

export interface AppConfig {
  scanPaths: ScanPath[];
  groups: RepoGroup[];
  onboarding: OnboardingState;
  ai?: AiSettings | null;
  machines?: Machine[];
}

export interface OperationResult {
  repoPath: string;
  success: boolean;
  output: string;
  error: string | null;
  /** Shared with this invocation's Git step events (specs/004, contract C1). */
  runId: string | null;
  /** HEAD hash after a successful commit; null for group actions and failures. */
  commitHash: string | null;
  /** Honest outcome; a dropped stream is `unknown`, never success. */
  outcome?: 'success' | 'failed' | 'unknown';
  errorCode?: string | null;
}

export interface BranchInfo {
  name: string;
  repoCount: number;
}

export type FileChangeStatus = 'modified' | 'new' | 'deleted' | 'renamed' | 'conflict';

export interface FileChange {
  path: string;
  status: FileChangeStatus;
}

// --- Read-only change viewer (specs/004-diff-viewer, data-model E2–E8) ---

export type ReviewMode = 'unsaved' | 'save';
export type ReviewOrigin = 'row' | 'saveChanges' | 'activity';
export type DisplayMode = 'sideBySide' | 'unified' | 'raw';
export type ProjectComparisonState = 'ready' | 'empty' | 'unreadable' | 'unavailable';
export type DiffFileStatus = 'new' | 'modified' | 'deleted' | 'renamed' | 'conflict';
export type DiffFileKind = 'text' | 'image' | 'binary';
export type PreviewNotice = 'too-large' | 'unsupported' | 'corrupt' | 'missing';
export type ImagePreviewState = 'ready' | 'too-large' | 'unsupported' | 'corrupt' | 'missing';

export interface ReviewSummary {
  fileCount: number;
  addedLines: number;
  removedLines: number;
}

export interface ReviewError {
  code: string;
  detail?: string | null;
}

export interface SavedCommit {
  hash: string;
  message: string;
  timestamp: number;
}

export interface DiffFileEntry {
  path: string;
  oldPath: string | null;
  status: DiffFileStatus;
  kind: DiffFileKind;
  whitespaceOnly: boolean;
  addedLines: number;
  removedLines: number;
}

export interface ProjectComparison {
  path: string;
  name: string;
  mode: ReviewMode;
  state: ProjectComparisonState;
  files: DiffFileEntry[];
  summary: ReviewSummary;
  saved: SavedCommit | null;
  error: ReviewError | null;
  /** Machine display name; null/absent = this computer. */
  machine?: string | null;
  /** Bounded diff digest for the open comparison (specs/006, R6). */
  contentToken?: string;
}

export type DiffRowKind = 'same' | 'changed' | 'added' | 'removed';

export interface DiffRow {
  kind: DiffRowKind;
  oldNumber?: number | null;
  newNumber?: number | null;
  oldText?: string | null;
  newText?: string | null;
}

export interface DiffFold {
  kind: 'fold';
  oldStart: number;
  newStart: number;
  count: number;
  rows: DiffRow[];
}

export type DiffLine = DiffRow | DiffFold;

export interface TextPreview {
  rows: DiffLine[];
  truncated: boolean;
  truncationReason: 'bytes' | 'lines' | null;
  raw: string | null;
  language: string | null;
}

export interface ImageSide {
  dataUrl: string;
  width: number;
  height: number;
  bytes: number;
}

export interface ImagePreview {
  state: ImagePreviewState;
  old: ImageSide | null;
  new: ImageSide | null;
}

export interface BinaryPreview {
  oldBytes: number;
  newBytes: number;
}

export interface DiffPreview {
  notice: PreviewNotice | null;
  text?: TextPreview | null;
  image?: ImagePreview | null;
  binary?: BinaryPreview | null;
}

export interface FilePreview extends DiffFileEntry, DiffPreview {}

export interface SaveRef {
  runId: string;
  repoPath: string;
  commitHash: string;
  savedAt: string;
}

export interface ReviewProjectRequest {
  path: string;
  mode: ReviewMode;
  commitHash?: string;
}

export interface ReviewFileRequest {
  path: string;
  mode: ReviewMode;
  commitHash?: string;
  filePath: string;
  oldPath?: string | null;
}

export interface OperationProgressEvent {
  repoPath: string;
  operation: 'fetch' | 'pull' | 'push' | 'checkout' | 'stash';
  status: 'pending' | 'running' | 'success' | 'failed';
  message?: string;
}

export type GitStepStatus = 'running' | 'ok' | 'failed' | 'skipped';

export interface GitStepEvent {
  runId: string;
  repoPath: string;
  macroId: string;
  title: string;
  stepIndex: number;
  comment: string;
  command: string;
  status: GitStepStatus;
  durationMs: number;
  message: string | null;
  alias: string | null;
  machine?: string | null;
}

export interface GitLogRow {
  key: string;
  stepIndex: number;
  comment: string;
  command: string;
  alias: string | null;
  status: GitStepStatus;
  repoPaths: string[];
  message: string | null;
}

export interface GitRun {
  runId: string;
  title: string;
  macroId: string;
  status: GitStepStatus;
  durationMs: number;
  rows: GitLogRow[];
  finishedAt: string;
}

export type ScanProgressPhase = 'started' | 'found' | 'tick' | 'inspected' | 'done';

/** Live scan progress payload (contracts/scan-progress-event.md §C4). */
export interface ScanProgressEvent {
  phase: ScanProgressPhase;
  runId: string;
  roots?: string[];
  startedAt?: number;
  root?: string;
  path?: string;
  name?: string;
  kind?: RepoKind;
  currentDir?: string;
  foundCount?: number;
  elapsedMs?: number;
  error?: string | null;
  /** Machine display name for remote discovery; null/absent = this computer. */
  machine?: string | null;
}

export interface ScanActivityEntry {
  name: string;
  root: string;
  kind: RepoKind | null;
  inspected: boolean;
}

export interface ScanActivityFinished {
  count: number;
  elapsedMs: number;
  error?: string | null;
}

export interface ScanActivityState {
  runId: string;
  roots: string[];
  running: boolean;
  currentDir: string | null;
  currentRoot: string | null;
  startedAt: number;
  entries: Map<string, ScanActivityEntry>;
  finished: ScanActivityFinished | null;
  modalOpen: boolean;
  summaryVisible: boolean;
  elapsedMs: number;
}

export type CommitGenPhase = 'started' | 'done' | 'error';

/** One AI-drafted Conventional Commit message (contract C4 §payload). */
export interface CommitDraft {
  type: string;
  scope: string | null;
  subject: string;
  body: string | null;
  rendered: string;
}

/** Live commit-message generation event (contracts/commitgen-events.md §C4). */
export interface CommitGenEvent {
  phase: CommitGenPhase;
  runId: string;
  path: string;
  draft?: CommitDraft;
  error?: string | null;
}

export type CommitGenRowStatus = 'idle' | 'generating' | 'ready' | 'error';

/** One dialog row while a generation run is live (data-model §CommitGenRow). */
export interface RepoDraftRow {
  path: string;
  name: string;
  status: CommitGenRowStatus;
  message: string;
  dirty: boolean;
  error: string | null;
}

/** Non-secret AI settings as exposed by the backend (data-model §AiSettings). */
export interface AiSettings {
  baseUrl: string;
  model: string;
  apiKeyEnv: string;
  maxToolCalls: number;
  diffBudgetChars: number;
}

// --- Commit history timeline (specs/007-history-timeline, data-model E1–E9) ---

export type HistoryScope =
  | { kind: 'repo'; repoKey: string }
  | { kind: 'group'; groupId: string }
  | { kind: 'all' };

export interface HistorySource {
  key: string;
  name: string;
  parentName: string | null;
  path: string;
  machine: string | null;
}

/** Alias for a resolved source descriptor used as a repository reference. */
export type HistoryRepositoryRef = HistorySource;

export type HistorySourceState = 'ok' | 'empty' | 'unavailable';

export interface HistorySourceStatus {
  source: HistorySource;
  state: HistorySourceState;
  errorCode: string | null;
}

export interface HistoryEntry {
  repoKey: string;
  repoName: string;
  machine: string | null;
  hash: string;
  shortHash: string;
  message: string;
  author: string;
  timestamp: number;
  isMerge: boolean;
  isRoot: boolean;
}

export interface HistoryCursor {
  anchor: string;
  lastTimestamp: number | null;
  lastHash: string | null;
}

export interface HistorySourceCursor {
  source: HistorySource;
  cursor: HistoryCursor;
}

export interface HistoryContinuation {
  sources: HistorySourceCursor[];
}

export interface HistoryRequest {
  scope: HistoryScope;
  groupFilterIds?: string[];
  repositories?: string[];
  continuation?: HistoryContinuation | null;
  pageSize?: number | null;
}

export interface HistoryPage {
  entries: HistoryEntry[];
  hasMore: boolean;
  cursors: HistorySourceCursor[];
  sources: HistorySourceStatus[];
}
