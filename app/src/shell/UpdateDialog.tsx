import { useEffect } from 'react';
import { Dialog, DialogButton } from '@/components/Dialog';
import { desktop, type UpdateSnapshot } from '@/desktop';
import { ReleaseNotes } from './ReleaseNotes';
import { closeUpdateDialog, useSoftwareUpdate, useUpdateDialog } from './softwareUpdate';

/**
 * The desktop app's Software Update popup, the Android app's
 * UpdateAvailableDialog: it opens by itself once per session for each new
 * release of TeamBitChord/BitChord-PC, and the sidebar's Update row opens it
 * again. Download Now fetches this machine's installer (progress fills the
 * bar), then Install Now runs it. Closing it never cancels a download.
 */
export function SoftwareUpdateHost() {
  const snapshot = useSoftwareUpdate();
  const open = useUpdateDialog((s) => s.open);
  const version = snapshot?.available?.version ?? null;

  useEffect(() => {
    if (!version) {
      closeUpdateDialog();
      return;
    }
    if (useUpdateDialog.getState().promptedVersion !== version) {
      useUpdateDialog.setState({ open: true, promptedVersion: version });
    }
  }, [version]);

  if (!open || !snapshot?.available) return null;
  return <UpdateDialog snapshot={snapshot} onClose={closeUpdateDialog} />;
}

const INSTALL_HINT: Record<UpdateSnapshot['installKind'], string> = {
  nsis: 'ame will close, update and open again.',
  dmg: 'ame will close and open the installer. Drag ame into Applications to replace this version.',
  appimage: 'ame will restart on the new version.',
  deb: 'Your system will prompt to install the package and restart ame.',
  source: 'ame will pull the latest update, rebuild and restart automatically.',
};

export function UpdateDialog({ snapshot, onClose }: { snapshot: UpdateSnapshot; onClose: () => void }) {
  const update = snapshot.available!;
  const { download } = snapshot;
  const isSource = snapshot.installKind === 'source';
  const name = `ame ${update.version}`;
  const updates = desktop?.updates;
  const openRelease = () => void updates?.openRelease();

  const message =
    download.state === 'downloading'
      ? isSource
        ? `Updating ${name} and rebuilding…`
        : `Downloading ${name}…`
      : download.state === 'ready'
        ? `${name} is ready to install. ${INSTALL_HINT[snapshot.installKind]}`
        : download.state === 'failed'
          ? isSource
            ? `Couldn’t update ${name}.`
            : `Couldn’t download ${name}.`
          : isSource
            ? `${name} is available. You have ${snapshot.currentVersion}. ${INSTALL_HINT.source}`
            : update.asset
              ? `${name} is available to download. You have ${snapshot.currentVersion}.`
              : `${name} is available on GitHub. You have ${snapshot.currentVersion}.`;

  const actions =
    download.state === 'downloading' ? (
      <DialogButton onClick={() => void updates?.cancel()}>Cancel</DialogButton>
    ) : download.state === 'ready' ? (
      <>
        <DialogButton onClick={onClose}>Later</DialogButton>
        <DialogButton tone="primary" autoFocus onClick={() => void updates?.install()}>
          Install Now
        </DialogButton>
      </>
    ) : download.state === 'failed' ? (
      <>
        <DialogButton onClick={openRelease}>Open Releases Page</DialogButton>
        <DialogButton tone="primary" autoFocus onClick={() => void (isSource ? updates?.install() : updates?.download())}>
          Try Again
        </DialogButton>
      </>
    ) : isSource ? (
      <>
        <DialogButton onClick={onClose}>Remind Me Later</DialogButton>
        <DialogButton tone="primary" autoFocus onClick={() => void updates?.install()}>
          Update & Restart
        </DialogButton>
      </>
    ) : update.asset ? (
      <>
        <DialogButton onClick={onClose}>Remind Me Later</DialogButton>
        <DialogButton tone="primary" autoFocus onClick={() => void updates?.download()}>
          Download Now
        </DialogButton>
      </>
    ) : (
      <>
        <DialogButton onClick={onClose}>Remind Me Later</DialogButton>
        <DialogButton tone="primary" autoFocus onClick={openRelease}>
          Open Releases Page
        </DialogButton>
      </>
    );

  const fraction = download.state === 'downloading' ? download.fraction : null;

  return (
    <Dialog role="alertdialog" title="Software Update" description={message} onClose={onClose} actions={actions}>
      {(download.state === 'downloading' || download.state === 'failed') && (
        <div className="flex flex-col gap-1.5">
          <div
            className="h-1 overflow-hidden rounded-full bg-quinary"
            role="progressbar"
            aria-label="Download progress"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={fraction === null ? undefined : Math.round(fraction * 100)}
          >
            {download.state === 'downloading' && (
              <div
                className={`h-full rounded-full bg-key transition-[width] duration-150 ${fraction === null ? 'w-1/3 animate-pulse' : ''}`}
                style={fraction === null ? undefined : { width: `${fraction * 100}%` }}
              />
            )}
          </div>
          {download.state === 'failed' && <p className="type-footnote text-destructive">{download.message}</p>}
        </div>
      )}
      {update.notes && (
        <div className="flex flex-col gap-1.5 border-t border-quinary pt-3">
          <h3 className="type-subhead-emphasized text-secondary">What’s new</h3>
          <div className="max-h-[220px] overflow-y-auto overscroll-contain pe-1">
            <ReleaseNotes markdown={update.notes} />
          </div>
        </div>
      )}
    </Dialog>
  );
}
