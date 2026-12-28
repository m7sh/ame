import { useEffect, useState } from 'react';
import { Dialog, DialogButton } from '@/components/Dialog';
import { desktop } from '@/desktop';
import { ReleaseNotes } from './ReleaseNotes';

/** Shown when the release notes carry no image of their own. */
const FALLBACK_BANNER = 'https://raw.githubusercontent.com/kushagrasinghx/BitChord/main/Banner.png';

/** Every image a body embeds: a Markdown image or an HTML `<img>`. */
const IMAGES = /!\[[^\]]*\]\([^)]*\)|<img\b[^>]*>/gi;
const MARKDOWN_SRC = /^!\[[^\]]*\]\(\s*<?(https?:\/\/[^)\s>]+)/i;
const HTML_SRC = /\bsrc=["'](https?:\/\/[^"']+)["']/i;

/**
 * The first image a release body embeds (its banner), whichever form it takes, and the
 * body without any image: ReleaseNotes draws text only, so any other image would show as
 * raw markup.
 */
export function firstImage(markdown: string): { url: string; without: string } | null {
  let url: string | null = null;
  const without = markdown.replace(IMAGES, (image) => {
    url ??= (MARKDOWN_SRC.exec(image) ?? HTML_SRC.exec(image))?.[1] ?? null;
    return '';
  });
  return url ? { url, without } : null;
}

interface VersionNotes {
  version: string;
  notes: string | null;
  releaseUrl: string | null;
}

/**
 * "What's new" for the running version, opened from its number in Settings'
 * footer: the GitHub release notes for this exact version, read by the
 * desktop's main process (desktop/src/updates.ts), under the release's own
 * banner image (or BitChord's when the notes have none).
 */
export function VersionNotesDialog({ version, onClose }: { version: string; onClose: () => void }) {
  const [state, setState] = useState<{ loading: boolean; notes: VersionNotes | null }>({ loading: true, notes: null });
  // Every banner address that failed to load, so none is tried twice (two failing ones would otherwise alternate).
  const [failedBanners, setFailedBanners] = useState<ReadonlySet<string>>(() => new Set());

  useEffect(() => {
    let alive = true;
    const ask = desktop?.updates?.notes?.() ?? Promise.resolve(null);
    void ask
      .then((notes) => alive && setState({ loading: false, notes }))
      .catch(() => alive && setState({ loading: false, notes: null }));
    return () => {
      alive = false;
    };
  }, []);

  const embedded = state.notes?.notes ? firstImage(state.notes.notes) : null;
  // The release's own banner, then the fallback if it has none (or fails to load).
  const banner =
    embedded && !failedBanners.has(embedded.url)
      ? embedded.url
      : !failedBanners.has(FALLBACK_BANNER)
        ? FALLBACK_BANNER
        : null;

  const openRelease = () => {
    const url = state.notes?.releaseUrl;
    if (url && desktop?.openExternal) desktop.openExternal(url);
    else void desktop?.updates?.openRelease();
  };

  return (
    <Dialog
      title={`ame ${version}`}
      description={
        state.loading
          ? 'Looking up what changed in this version…'
          : state.notes?.notes
            ? 'What’s new in this version.'
            : 'No release notes found for this version.'
      }
      onClose={onClose}
      actions={
        <>
          <DialogButton onClick={openRelease}>Open on GitHub</DialogButton>
          <DialogButton tone="primary" autoFocus onClick={onClose}>
            Done
          </DialogButton>
        </>
      }
    >
      {banner && (
        <img
          src={banner}
          alt=""
          loading="lazy"
          referrerPolicy="no-referrer"
          className="w-full rounded-[10px] object-cover"
          onError={() => setFailedBanners((failed) => new Set(failed).add(banner))}
        />
      )}
      {state.notes?.notes && (
        <div className="max-h-[280px] overflow-y-auto overscroll-contain pe-1">
          <ReleaseNotes markdown={embedded?.without ?? state.notes.notes} />
        </div>
      )}
    </Dialog>
  );
}
