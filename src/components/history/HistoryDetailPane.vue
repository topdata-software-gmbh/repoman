<script setup lang="ts">
import { computed } from 'vue';
import { TdBadge } from '@topdata-software-gmbh/ui-kit-web-vue3';
import { t } from '../../lib/i18n';
import {
  displayCommitMessage,
  displayShortHash,
  formatExactTime,
  formatRelativeTime,
} from '../../lib/history';
import { useHistoryStore } from '../../stores/historyStore';
import ReviewContent from '../reviews/ReviewContent.vue';
import ReviewNotice from '../reviews/ReviewNotice.vue';
import type { DisplayMode } from '../../types/domain';

const historyStore = useHistoryStore();

const selectedEntry = computed(() => historyStore.selectedEntry);
const selectedComparison = computed(() => historyStore.selectedComparison);
const selectedPreview = computed(() => historyStore.selectedPreview);
const selectedFile = computed(() => historyStore.selectedFile);
const loadingProject = computed(
  () => historyStore.loadingDetail && selectedComparison.value === null,
);
const repoLabel = computed(() => {
  const entry = selectedEntry.value;
  if (!entry) return '';
  return (
    historyStore.displaySources.get(entry.repoKey)?.label ??
    historyStore.selectedSource?.name ??
    entry.repoName
  );
});
const showMachine = computed(() => {
  const entry = selectedEntry.value;
  if (!entry) return false;
  const source = historyStore.displaySources.get(entry.repoKey);
  return Boolean(source?.showMachine && (entry.machine ?? historyStore.selectedSource?.machine));
});
const machineLabel = computed(() => {
  const entry = selectedEntry.value;
  return entry?.machine ?? historyStore.selectedSource?.machine ?? null;
});
const regionLabel = computed(() => {
  const entry = selectedEntry.value;
  if (!entry) return t('history.detail.emptySelection.title');
  return t('history.detail.region', {
    message: displayCommitMessage(entry.message),
    repo: repoLabel.value,
    time: formatExactTime(entry.timestamp),
    hash: displayShortHash(entry),
  });
});
const displayMode = computed<DisplayMode>({
  get: () => historyStore.displayMode,
  set: (mode) => historyStore.setDisplayMode(mode),
});

function selectFile(path: string): void {
  historyStore.selectFile(path);
}
</script>

<template>
  <section
    role="region"
    :aria-label="regionLabel"
    :aria-busy="historyStore.loadingDetail || historyStore.loadingFile ? 'true' : undefined"
    class="flex min-h-0 min-w-0 flex-1 flex-col gap-3"
  >
    <template v-if="selectedEntry">
      <header class="rounded-lg border border-border bg-surface px-4 py-3">
        <div class="flex flex-wrap items-start justify-between gap-2">
          <div class="min-w-0">
            <h2 class="truncate text-sm font-semibold text-fg" :title="selectedEntry.message">
              {{ displayCommitMessage(selectedEntry.message) }}
            </h2>
            <p class="mt-1 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-fg-muted">
              <span class="truncate font-medium text-fg">{{ repoLabel }}</span>
              <span v-if="showMachine && machineLabel" class="truncate">{{ machineLabel }}</span>
              <span aria-hidden="true">·</span>
              <span class="truncate" :title="selectedEntry.author">{{ selectedEntry.author }}</span>
              <span aria-hidden="true">·</span>
              <time
                :datetime="new Date(selectedEntry.timestamp * 1000).toISOString()"
                :title="formatExactTime(selectedEntry.timestamp)"
                :aria-label="`${formatRelativeTime(selectedEntry.timestamp)}, ${formatExactTime(selectedEntry.timestamp)}`"
              >
                {{ formatRelativeTime(selectedEntry.timestamp) }}
              </time>
              <span aria-hidden="true">·</span>
              <span class="font-mono text-[11px] text-fg-dim">
                {{ displayShortHash(selectedEntry) }}
              </span>
            </p>
          </div>
          <div class="flex shrink-0 flex-wrap items-center gap-1.5">
            <TdBadge v-if="selectedEntry.isMerge" variant="info" size="sm">
              {{ t('history.detail.mergeLabel') }}
            </TdBadge>
            <TdBadge v-if="selectedEntry.isRoot" variant="neutral" size="sm">
              {{ t('history.detail.rootLabel') }}
            </TdBadge>
          </div>
        </div>

        <p
          v-if="selectedEntry.isMerge"
          class="mt-2 rounded border border-border bg-canvas px-2.5 py-2 text-xs leading-relaxed text-fg-muted"
          role="note"
        >
          {{ t('history.mergeExplanation') }}
        </p>
        <p
          v-if="selectedEntry.isRoot"
          class="mt-2 rounded border border-border bg-canvas px-2.5 py-2 text-xs leading-relaxed text-fg-muted"
          role="note"
        >
          {{ t('history.rootExplanation') }}
        </p>
      </header>

      <ReviewContent
        :comparison="selectedComparison"
        :preview="selectedPreview"
        :selected-path="selectedFile"
        :display-mode="displayMode"
        :loading-project="loadingProject"
        :loading-file="historyStore.loadingFile"
        @select-file="selectFile"
        @update:display-mode="displayMode = $event"
      >
        <template #empty-title>{{ t('history.detail.emptyCommit.title') }}</template>
        <template #empty-text>{{ t('history.detail.emptyCommit.text') }}</template>
      </ReviewContent>
    </template>

    <ReviewNotice
      v-else
      :title="t('history.detail.emptySelection.title')"
      :message="t('history.detail.emptySelection.text')"
    />
  </section>
</template>
