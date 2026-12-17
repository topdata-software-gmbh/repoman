import { mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it } from 'vitest';
import ReviewContent from '../reviews/ReviewContent.vue';
import { setLanguage } from '../../lib/i18n';
import type {
  DiffFileEntry,
  FilePreview,
  ProjectComparison,
} from '../../types/domain';

function file(path: string, overrides: Partial<DiffFileEntry> = {}): DiffFileEntry {
  return {
    path,
    oldPath: null,
    status: 'modified',
    kind: 'text',
    whitespaceOnly: false,
    addedLines: 2,
    removedLines: 1,
    ...overrides,
  };
}

function comparison(
  files: DiffFileEntry[],
  state: ProjectComparison['state'] = 'ready',
  errorCode?: string,
): ProjectComparison {
  return {
    path: '/srv/a',
    name: 'a',
    mode: 'save',
    state,
    files: state === 'ready' ? files : [],
    summary: { fileCount: files.length, addedLines: 2, removedLines: 1 },
    saved: null,
    error: errorCode ? { code: errorCode } : null,
  };
}

function textPreview(path = 'a.ts'): FilePreview {
  return {
    path,
    oldPath: null,
    status: 'modified',
    kind: 'text',
    whitespaceOnly: false,
    addedLines: 2,
    removedLines: 1,
    notice: null,
    text: {
      rows: [{ kind: 'changed', oldNumber: 1, newNumber: 1, oldText: 'old', newText: 'new' }],
      truncated: false,
      truncationReason: null,
      raw: 'old\nnew\n',
      language: 'typescript',
    },
  };
}

function binaryPreview(path = 'vendor/library.dll'): FilePreview {
  return {
    path,
    oldPath: null,
    status: 'modified',
    kind: 'binary',
    whitespaceOnly: false,
    addedLines: 0,
    removedLines: 0,
    notice: 'unsupported',
    binary: { oldBytes: 1024, newBytes: 2048 },
  };
}

function imagePreview(path = 'logo.png'): FilePreview {
  return {
    path,
    oldPath: null,
    status: 'modified',
    kind: 'image',
    whitespaceOnly: false,
    addedLines: 0,
    removedLines: 0,
    notice: null,
    image: {
      state: 'ready',
      old: { dataUrl: 'data:image/png;base64,AA==', width: 10, height: 10, bytes: 10 },
      new: { dataUrl: 'data:image/png;base64,BB==', width: 12, height: 12, bytes: 20 },
    },
  };
}

function props(overrides: Record<string, unknown> = {}) {
  return {
    comparison: comparison([file('a.ts')]),
    preview: textPreview(),
    selectedPath: 'a.ts',
    displayMode: 'sideBySide' as const,
    loadingProject: false,
    loadingFile: false,
    ...overrides,
  };
}

beforeEach(() => {
  setLanguage('en');
});

describe('ReviewContent', () => {
  it('shows a labelled loading state while the project is loading', () => {
    const wrapper = mount(ReviewContent, {
      props: props({ comparison: null, preview: null, selectedPath: null, loadingProject: true }),
    });
    expect(wrapper.text()).toContain('Reading changes…');
    expect(wrapper.find('[role="status"]').exists()).toBe(true);
  });

  it('renders unavailable, unreadable, and empty states exactly like the modal viewer', () => {
    const unavailable = mount(ReviewContent, {
      props: props({
        comparison: comparison([], 'unavailable', 'save-not-found'),
        preview: null,
      }),
    });
    expect(unavailable.text()).toContain('This saved state is no longer available');
    expect(unavailable.text()).toContain('Choose another entry');

    const unreadable = mount(ReviewContent, {
      props: props({
        comparison: comparison([], 'unreadable', 'not-a-repository'),
        preview: null,
      }),
    });
    expect(unreadable.text()).toContain('This project cannot be opened');
    expect(unreadable.text()).toContain('This folder is no longer a Git project.');

    const empty = mount(ReviewContent, {
      props: props({ comparison: comparison([], 'empty'), preview: null }),
    });
    expect(empty.text()).toContain('No unsaved changes');

    const customEmpty = mount(ReviewContent, {
      props: props({ comparison: comparison([], 'empty'), preview: null }),
      slots: {
        'empty-title': 'Nothing changed in this save',
        'empty-text': 'Pick another save.',
      },
    });
    expect(customEmpty.text()).toContain('Nothing changed in this save');
    expect(customEmpty.text()).toContain('Pick another save.');
    expect(customEmpty.text()).not.toContain('No unsaved changes');
  });

  it('emits select-file and update:display-mode from the ready state', async () => {
    const wrapper = mount(ReviewContent, {
      props: props({
        comparison: comparison([file('a.ts'), file('b.ts')]),
        preview: textPreview(),
      }),
    });
    const options = wrapper.findAll('[role="option"]');
    expect(options).toHaveLength(2);
    await options[1].trigger('click');
    expect(wrapper.emitted('select-file')?.[0]).toEqual(['b.ts']);

    const unified = wrapper.findAll('button').find((button) => button.text() === 'Unified');
    expect(unified).toBeDefined();
    await unified?.trigger('click');
    expect(wrapper.emitted('update:display-mode')?.[0]).toEqual(['unified']);
  });

  it('renders binary and image previews with notices and bounds preserved', () => {
    const binary = mount(ReviewContent, {
      props: props({
        comparison: comparison([file('vendor/library.dll', { kind: 'binary' })]),
        selectedPath: 'vendor/library.dll',
        preview: binaryPreview(),
      }),
    });
    expect(binary.text()).toContain('Binary file changed');
    expect(binary.text()).toContain('1.0 KB');
    expect(binary.text()).toContain('2.0 KB');
    expect(binary.findAll('img')).toHaveLength(0);

    const image = mount(ReviewContent, {
      props: props({
        comparison: comparison([file('logo.png', { kind: 'image' })]),
        selectedPath: 'logo.png',
        preview: imagePreview(),
      }),
    });
    expect(image.findAll('img')).toHaveLength(2);
    expect(image.text()).toContain('Before');
    expect(image.text()).toContain('After');
  });

  it('shows the file-loading state and the no-selection notice', () => {
    const loadingFile = mount(ReviewContent, {
      props: props({ loadingFile: true }),
    });
    expect(loadingFile.text()).toContain('Reading this file…');
    expect(loadingFile.find('[role="status"]').exists()).toBe(true);

    const noSelection = mount(ReviewContent, {
      props: props({ selectedPath: null, preview: null }),
    });
    expect(noSelection.text()).toContain('Choose a file on the left to see its changes.');
  });
});
