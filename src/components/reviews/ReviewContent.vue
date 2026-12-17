<script setup lang="ts">
import { computed } from 'vue';
import { TdSpinner } from '@topdata-software-gmbh/ui-kit-web-vue3';
import { t } from '../../lib/i18n';
import { errorLabelKey, formatBytes, noticeLabelKey } from '../../lib/review';
import type { DisplayMode, FilePreview, ProjectComparison } from '../../types/domain';
import ReviewFileList from './ReviewFileList.vue';
import ReviewImageDiff from './ReviewImageDiff.vue';
import ReviewNotice from './ReviewNotice.vue';
import ReviewTextDiff from './ReviewTextDiff.vue';

const props = defineProps<{
  comparison: ProjectComparison | null;
  preview: FilePreview | null;
  selectedPath: string | null;
  displayMode: DisplayMode;
  loadingProject: boolean;
  loadingFile: boolean;
}>();

const emit = defineEmits<{
  'select-file': [path: string];
  'update:display-mode': [mode: DisplayMode];
}>();

const unreadable = computed(() => props.comparison?.state === 'unreadable');
const unavailable = computed(() => props.comparison?.state === 'unavailable');
const empty = computed(() => props.comparison?.state === 'empty');
const ready = computed(() => props.comparison?.state === 'ready');
</script>

<template>
  <div
    v-if="props.loadingProject"
    class="flex flex-1 items-center justify-center gap-2 text-xs text-fg-muted"
    role="status"
  >
    <TdSpinner size="sm" :label="t('review.loading')" />
    {{ t('review.loading') }}
  </div>

  <ReviewNotice
    v-else-if="unavailable"
    :title="
      props.comparison?.error?.code === 'head-not-found'
        ? t('review.headNotFound.title')
        : t('review.unavailable.title')
    "
    :message="
      props.comparison?.error?.code === 'head-not-found'
        ? t('review.headNotFound.text')
        : props.comparison?.error?.code?.startsWith('machine-')
          ? t(errorLabelKey(props.comparison?.error?.code))
          : t('review.unavailable.text')
    "
    tone="warning"
  />

  <ReviewNotice
    v-else-if="unreadable"
    :title="t('review.unreadable.title')"
    :message="t(errorLabelKey(props.comparison?.error?.code))"
    tone="error"
  />

  <div
    v-else-if="empty"
    class="rounded-lg border border-border bg-surface px-4 py-6 text-center text-fg-muted"
    role="status"
  >
    <p class="text-sm font-medium text-fg">
      <slot name="empty-title">{{ t('review.empty.title') }}</slot>
    </p>
    <p class="mt-1 text-xs text-fg-muted">
      <slot name="empty-text">{{ t('review.empty.text') }}</slot>
    </p>
  </div>

  <div v-else-if="ready" class="grid min-h-0 flex-1 grid-cols-[minmax(14rem,22rem)_1fr] gap-4">
    <ReviewFileList
      :files="props.comparison?.files ?? []"
      :selected-path="props.selectedPath"
      @select="emit('select-file', $event)"
    />

    <section class="flex min-h-0 min-w-0 flex-col" :aria-label="t('review.preview')">
      <div
        v-if="props.loadingFile"
        class="flex flex-1 items-center justify-center gap-2 text-xs text-fg-muted"
        role="status"
      >
        <TdSpinner size="sm" :label="t('review.loadingFile')" />
        {{ t('review.loadingFile') }}
      </div>

      <ReviewNotice
        v-else-if="!props.selectedPath || !props.preview"
        :title="t('review.noSelection')"
      />

      <template v-else>
        <p class="mb-2 truncate font-mono text-xs text-fg-muted" :title="props.preview.path">
          {{ props.preview.path }}
        </p>

        <ReviewImageDiff v-if="props.preview.image" :preview="props.preview" />

        <div
          v-else-if="props.preview.binary"
          class="rounded-lg border border-border bg-surface px-4 py-6 text-center"
        >
          <p class="text-sm font-medium text-fg">{{ t('review.binary.changed') }}</p>
          <p class="mt-1 text-xs text-fg-muted">
            {{
              t('review.binary.size', {
                before: formatBytes(props.preview.binary.oldBytes),
                after: formatBytes(props.preview.binary.newBytes),
              })
            }}
          </p>
        </div>

        <ReviewNotice
          v-else-if="props.preview.text && props.preview.notice"
          :title="t(noticeLabelKey(props.preview.notice) ?? 'review.notice.missing')"
          tone="warning"
        />

        <ReviewTextDiff
          v-else-if="props.preview.text"
          :preview="props.preview.text"
          :path="props.preview.path"
          :display-mode="props.displayMode"
          @update:display-mode="emit('update:display-mode', $event)"
        />
      </template>
    </section>
  </div>
</template>
