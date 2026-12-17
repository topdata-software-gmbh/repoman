<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue';
import { TdBadge, TdButton, TdSpinner } from '@topdata-software-gmbh/ui-kit-web-vue3';
import { t } from '../../lib/i18n';
import {
  displayCommitMessage,
  displayShortHash,
  entryKeyOf,
  formatExactTime,
  formatRelativeTime,
  historyEndOfList,
  historyErrorLabelKey,
  historyScopeName,
  isEditableHistoryTarget,
  type HistoryEmptyStateAction,
} from '../../lib/history';
import { useHistoryStore } from '../../stores/historyStore';
import { useRepoStore } from '../../stores/repoStore';
import ReviewNotice from '../reviews/ReviewNotice.vue';
import type { HistoryEntry } from '../../types/domain';

const props = withDefaults(
  defineProps<{
    showNotices?: boolean;
  }>(),
  { showNotices: true },
);

const emit = defineEmits<{
  'entry-activated': [];
}>();

const historyStore = useHistoryStore();
const repoStore = useRepoStore();

const rowElements = ref<Array<HTMLElement | null>>([]);
const scrollContainer = ref<HTMLElement | null>(null);

watch(
  () => historyStore.scrollResetToken,
  () => {
    if (scrollContainer.value) scrollContainer.value.scrollTop = 0;
  },
);

const showRepository = computed(() => historyStore.scope.kind !== 'repo');
const scopeLabel = computed(() =>
  historyScopeName(historyStore.scope, repoStore.config.groups, historyStore.sources),
);
const focusedIndex = computed(() => {
  const index = historyStore.entries.findIndex(
    (entry) => entryKeyOf(entry) === historyStore.selectedEntryKey,
  );
  return index >= 0 ? index : 0;
});
const endOfList = computed(() =>
  historyEndOfList(historyStore.hasMore, historyStore.entries.length),
);
const showPartialNotice = computed(
  () =>
    props.showNotices &&
    !historyStore.listError &&
    historyStore.partialNotice !== null &&
    !(historyStore.scope.kind === 'repo' && historyStore.entries.length === 0),
);
const copyAnnouncement = computed(() => {
  if (historyStore.copyFeedback) {
    const entry = historyStore.entries.find(
      (candidate) => entryKeyOf(candidate) === historyStore.copyFeedback,
    );
    return t('history.copy.success', {
      hash: entry ? displayShortHash(entry) : '',
    });
  }
  if (historyStore.copyError) return t('history.copy.failure');
  return '';
});
const errorText = computed(() =>
  t(historyErrorLabelKey(historyStore.listError?.trim() ?? null)),
);

function setRowRef(element: unknown, index: number): void {
  rowElements.value[index] = element instanceof HTMLElement ? element : null;
}

function isSelected(entry: HistoryEntry): boolean {
  return historyStore.selectedEntryKey === entryKeyOf(entry);
}

function displaySource(entry: HistoryEntry) {
  return historyStore.displaySources.get(entry.repoKey) ?? null;
}

function repoLabel(entry: HistoryEntry): string {
  return displaySource(entry)?.label ?? entry.repoName;
}

function sourceTooltip(entry: HistoryEntry): string {
  return displaySource(entry)?.tooltip ?? entry.repoName;
}

function machineLabel(entry: HistoryEntry): string | null {
  const source = displaySource(entry);
  if (!source?.showMachine) return null;
  return entry.machine ?? null;
}

function messageText(entry: HistoryEntry): string {
  return displayCommitMessage(entry.message);
}

function shortHashOf(entry: HistoryEntry): string {
  return displayShortHash(entry);
}

function relativeTime(timestamp: number): string {
  return formatRelativeTime(timestamp);
}

function exactTime(timestamp: number): string {
  return formatExactTime(timestamp);
}

function isoTime(timestamp: number): string {
  return new Date(timestamp * 1000).toISOString();
}

function rowLabel(entry: HistoryEntry): string {
  const message = messageText(entry);
  const time = `${relativeTime(entry.timestamp)}, ${exactTime(entry.timestamp)}`;
  const hash = shortHashOf(entry);
  if (!showRepository.value) {
    return entry.isMerge
      ? t('history.row.labelRepoScopeMerge', {
          message,
          author: entry.author,
          time,
          hash,
        })
      : t('history.row.labelRepoScope', {
          message,
          author: entry.author,
          time,
          hash,
        });
  }
  return entry.isMerge
    ? t('history.row.label', {
        repo: repoLabel(entry),
        message,
        author: entry.author,
        time,
        hash,
      })
    : t('history.row.labelNoMerge', {
        repo: repoLabel(entry),
        message,
        author: entry.author,
        time,
        hash,
      });
}

function rowDescription(entry: HistoryEntry): string | undefined {
  return showRepository.value ? sourceTooltip(entry) : undefined;
}

function selectIndex(index: number): void {
  const entry = historyStore.entries[index];
  if (!entry) return;
  historyStore.selectEntry(entryKeyOf(entry));
  emit('entry-activated');
}

function activate(index: number): void {
  selectIndex(index);
}

function focusRow(index: number): void {
  rowElements.value[index]?.focus();
}

function onRowKeydown(event: KeyboardEvent, index: number): void {
  if (isEditableHistoryTarget(event.target)) return;
  const target = event.target as HTMLElement | null;
  if ((event.key === 'Enter' || event.key === ' ') && target?.closest('button')) {
    return;
  }
  const count = historyStore.entries.length;
  if (count === 0) return;
  switch (event.key) {
    case 'ArrowDown': {
      event.preventDefault();
      const next = Math.min(index + 1, count - 1);
      selectIndex(next);
      void nextTick(() => focusRow(next));
      break;
    }
    case 'ArrowUp': {
      event.preventDefault();
      const next = Math.max(index - 1, 0);
      selectIndex(next);
      void nextTick(() => focusRow(next));
      break;
    }
    case 'Home': {
      event.preventDefault();
      selectIndex(0);
      void nextTick(() => focusRow(0));
      break;
    }
    case 'End': {
      event.preventDefault();
      const last = count - 1;
      selectIndex(last);
      void nextTick(() => focusRow(last));
      break;
    }
    case 'Enter':
    case ' ': {
      event.preventDefault();
      selectIndex(index);
      break;
    }
    default:
      break;
  }
}

async function copy(entry: HistoryEntry): Promise<void> {
  await historyStore.copyEntryHash(entry);
}

function runEmptyAction(action: HistoryEmptyStateAction): void {
  switch (action) {
    case 'add-folder':
      repoStore.openAddScanPath();
      break;
    case 'clear-filter':
      void historyStore.clearGroupFilters();
      break;
    case 'refresh':
      void historyStore.refresh();
      break;
    case 'close':
      historyStore.close();
      break;
  }
}
</script>

<template>
  <section class="flex min-h-0 min-w-0 flex-1 flex-col gap-3">
    <ReviewNotice
      v-if="props.showNotices && historyStore.listError"
      :title="errorText"
      tone="warning"
    >
      <div class="mt-3 flex flex-wrap items-center justify-center gap-2">
        <TdButton size="sm" variant="secondary" @click="historyStore.retryList()">
          {{ t('history.retry') }}
        </TdButton>
        <TdButton size="sm" variant="ghost" @click="historyStore.close()">
          {{ t('history.closeAction') }}
        </TdButton>
      </div>
    </ReviewNotice>

    <ReviewNotice
      v-if="showPartialNotice && historyStore.partialNotice"
      :title="t(historyStore.partialNotice.titleKey)"
      :message="
        t(historyStore.partialNotice.textKey, {
          names: historyStore.partialNotice.names.join(', '),
        })
      "
      tone="warning"
    >
      <div class="mt-3 flex justify-center">
        <TdButton size="sm" variant="secondary" @click="historyStore.refresh()">
          {{ t('history.refresh') }}
        </TdButton>
      </div>
    </ReviewNotice>

    <div
      v-if="historyStore.loadingList && historyStore.entries.length === 0"
      class="flex flex-1 items-center justify-center gap-2 rounded-lg border border-border bg-surface px-4 py-8 text-xs text-fg-muted"
      role="status"
      aria-live="polite"
      aria-busy="true"
    >
      <TdSpinner size="sm" :label="t('history.loading')" />
      {{ t('history.loading') }}
    </div>

    <div
      v-else-if="historyStore.entries.length === 0 && historyStore.emptyState"
      class="flex flex-1 flex-col items-center justify-center rounded-lg border border-border bg-surface px-6 py-8 text-center"
      role="status"
      aria-live="polite"
    >
      <h2 class="text-sm font-semibold text-fg">
        {{ t(historyStore.emptyState.titleKey, historyStore.emptyState.params) }}
      </h2>
      <p class="mt-1.5 max-w-md text-xs leading-relaxed text-fg-muted">
        {{ t(historyStore.emptyState.textKey, historyStore.emptyState.params) }}
      </p>
      <TdButton
        v-if="historyStore.emptyState.action && historyStore.emptyState.actionKey"
        class="mt-4"
        size="sm"
        variant="secondary"
        @click="runEmptyAction(historyStore.emptyState.action)"
      >
        {{ t(historyStore.emptyState.actionKey) }}
      </TdButton>
    </div>

    <template v-else-if="historyStore.entries.length > 0">
      <div
        ref="scrollContainer"
        class="min-h-0 flex-1 overflow-auto rounded-lg border border-border bg-surface"
      >
        <table
          role="grid"
          :aria-label="t('history.list.label')"
          :aria-busy="historyStore.loadingList ? 'true' : undefined"
          class="w-full min-w-0 table-fixed border-collapse text-left"
        >
          <caption class="sr-only">
            {{
              t('history.list.caption', {
                scope: scopeLabel,
              })
            }}
          </caption>
          <thead
            class="sticky top-0 z-10 border-b border-border bg-surface/95 text-[11px] font-medium text-fg-muted backdrop-blur"
          >
            <tr role="row">
              <th
                v-if="showRepository"
                role="columnheader"
                scope="col"
                class="w-[20%] px-3 py-2.5"
              >
                {{ t('history.column.repository') }}
              </th>
              <th role="columnheader" scope="col" class="w-[38%] px-3 py-2.5">
                {{ t('history.column.message') }}
              </th>
              <th
                role="columnheader"
                scope="col"
                class="hidden w-[16%] px-3 py-2.5 md:table-cell"
              >
                {{ t('history.column.author') }}
              </th>
              <th role="columnheader" scope="col" class="w-[16%] px-3 py-2.5">
                {{ t('history.column.time') }}
              </th>
              <th
                role="columnheader"
                scope="col"
                class="hidden w-[10%] px-3 py-2.5 sm:table-cell"
              >
                {{ t('history.column.hash') }}
              </th>
            </tr>
          </thead>
          <tbody class="divide-y divide-border">
            <tr
              v-for="(entry, index) in historyStore.entries"
              :key="entryKeyOf(entry)"
              :ref="(element) => setRowRef(element, index)"
              role="row"
              :aria-selected="isSelected(entry)"
              :aria-label="rowLabel(entry)"
              :aria-description="rowDescription(entry)"
              :tabindex="index === focusedIndex ? 0 : -1"
              class="cursor-pointer transition-colors hover:bg-surface-hover focus-visible:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-primary"
              :class="{ 'bg-surface-hover': isSelected(entry) }"
              @click="activate(index)"
              @keydown="onRowKeydown($event, index)"
            >
              <td v-if="showRepository" role="gridcell" class="px-3 py-2.5 align-top">
                <span
                  class="block truncate text-xs font-medium text-fg"
                  :title="sourceTooltip(entry)"
                  :aria-description="sourceTooltip(entry)"
                >
                  {{ repoLabel(entry) }}
                </span>
                <span
                  v-if="machineLabel(entry)"
                  class="mt-0.5 block truncate text-[10px] text-fg-muted"
                >
                  {{ machineLabel(entry) }}
                </span>
              </td>
              <td role="gridcell" class="min-w-0 px-3 py-2.5 align-top">
                <span class="flex min-w-0 items-center gap-1.5">
                  <TdBadge v-if="entry.isMerge" variant="info" size="sm">
                    {{ t('history.mergeBadge') }}
                  </TdBadge>
                  <span class="truncate text-xs text-fg" :title="messageText(entry)">
                    {{ messageText(entry) }}
                  </span>
                </span>
              </td>
              <td role="gridcell" class="hidden px-3 py-2.5 align-top md:table-cell">
                <span class="block truncate text-xs text-fg-muted" :title="entry.author">
                  {{ entry.author }}
                </span>
              </td>
              <td role="gridcell" class="px-3 py-2.5 align-top">
                <time
                  class="block whitespace-nowrap text-xs text-fg-muted"
                  :datetime="isoTime(entry.timestamp)"
                  :title="exactTime(entry.timestamp)"
                  :aria-label="`${relativeTime(entry.timestamp)}, ${exactTime(entry.timestamp)}`"
                >
                  {{ relativeTime(entry.timestamp) }}
                </time>
              </td>
              <td role="gridcell" class="hidden px-3 py-2.5 align-top sm:table-cell">
                <button
                  type="button"
                  class="rounded px-1 font-mono text-[11px] text-fg-dim hover:bg-surface hover:text-fg focus-visible:bg-surface focus-visible:outline focus-visible:outline-2 focus-visible:outline-primary"
                  :aria-label="t('history.copyHashFor', { hash: shortHashOf(entry) })"
                  :title="t('history.copyHash')"
                  @click.stop="copy(entry)"
                  @keydown.stop
                >
                  {{ shortHashOf(entry) }}
                </button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>

      <div
        class="flex flex-wrap items-center justify-between gap-2 text-xs text-fg-muted"
        role="status"
        aria-live="polite"
      >
        <span
          v-if="historyStore.loadingMore"
          class="inline-flex items-center gap-2"
          aria-busy="true"
        >
          <TdSpinner size="sm" :label="t('history.loadingMore')" />
          {{ t('history.loadingMore') }}
        </span>
        <span v-else-if="endOfList">{{ t('history.endOfList') }}</span>
        <TdButton
          v-if="historyStore.hasMore && !historyStore.loadingList"
          size="sm"
          variant="secondary"
          :loading="historyStore.loadingMore"
          :disabled="historyStore.loadingMore"
          @click="historyStore.loadMore()"
        >
          {{ t('history.loadMore') }}
        </TdButton>
      </div>
    </template>

    <p class="sr-only" role="status" aria-live="polite">{{ copyAnnouncement }}</p>
  </section>
</template>
