import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useMemo, useState } from "react";
import {
  installUpdate,
  openReleaseNotes,
  skipUpdate,
  type ReleaseUpdate,
  type UpdateProgress,
} from "./config";

export interface UpdateDialogTexts {
  updateAvailableEyebrow: string;
  updateAvailableTitle: string;
  updateAvailablePrompt: string;
  updateNow: string;
  updateLater: string;
  updateSkip: string;
  updateReleaseNotes: string;
  updateDownloading: string;
  updateVerifying: string;
  updateInstalling: string;
  updateInstallingHint: string;
  updateStepDownload: string;
  updateStepVerify: string;
  updateStepInstall: string;
  updateFailed: string;
  updateRetry: string;
}

interface UpdateDialogProps {
  update: ReleaseUpdate;
  t: UpdateDialogTexts;
  standalone?: boolean;
  onClose: () => void;
}

type Stage = "prompt" | "downloading" | "verifying" | "installing" | "error";

const formatBytes = (bytes: number): string => {
  const mb = bytes / (1024 * 1024);
  return `${mb.toFixed(mb >= 10 ? 1 : 2)} MB`;
};

const formatSpeed = (bytesPerSec: number): string => {
  if (bytesPerSec <= 0) return "";
  const mb = bytesPerSec / (1024 * 1024);
  if (mb >= 1) return `${mb.toFixed(1)} MB/s`;
  return `${Math.max(1, Math.round(bytesPerSec / 1024))} KB/s`;
};

function cleanReleaseNotes(raw: string): string[] {
  return raw
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0 && !line.startsWith("## "))
    .map((line) =>
      line
        .replace(/^###\s+/, "")
        .replace(/^[-*]\s+/, "")
        .replace(/\*\*(.+?)\*\*/g, "$1")
        .replace(/`([^`]+)`/g, "$1")
    )
    .slice(0, 8);
}

const EN_COPY: UpdateDialogTexts = {
  updateAvailableEyebrow: "UPDATE AVAILABLE",
  updateAvailableTitle: "Camdok {version}",
  updateAvailablePrompt: "A new version is ready. Would you like to update now?",
  updateNow: "Update now",
  updateLater: "Later",
  updateSkip: "Skip this version",
  updateReleaseNotes: "Release notes",
  updateDownloading: "Downloading Camdok {version}…",
  updateVerifying: "Verifying package integrity…",
  updateInstalling: "Installing update…",
  updateInstallingHint: "Camdok will restart automatically in a moment.",
  updateStepDownload: "Download",
  updateStepVerify: "Verify",
  updateStepInstall: "Install",
  updateFailed: "Update download failed",
  updateRetry: "Try again",
};

export function UpdateDialog({ update, standalone = false, onClose }: UpdateDialogProps) {
  const t = EN_COPY;
  const [stage, setStage] = useState<Stage>("prompt");
  const [progress, setProgress] = useState<UpdateProgress | null>(null);
  const [errorText, setErrorText] = useState<string | null>(null);

  const busy = stage === "downloading" || stage === "verifying" || stage === "installing";

  useEffect(() => {
    let alive = true;
    const unlisten = listen<UpdateProgress>("update-progress", ({ payload }) => {
      if (!alive) return;
      setProgress(payload);
      if (payload.stage === "downloading" || payload.stage === "verifying" || payload.stage === "installing") {
        setStage(payload.stage);
      }
    });
    return () => {
      alive = false;
      unlisten.then((stop) => stop()).catch(() => {});
    };
  }, []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !busy) onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [busy, onClose]);

  const notes = useMemo(() => cleanReleaseNotes(update.notes), [update.notes]);

  const totalBytes = progress?.total ?? (update.size > 0 ? update.size : null);
  const downloadedBytes = progress?.downloaded ?? 0;
  const percent = stage === "verifying" || stage === "installing"
    ? 100
    : totalBytes && totalBytes > 0
      ? Math.min(100, Math.round((downloadedBytes / totalBytes) * 100))
      : 0;

  const startDownload = () => {
    setErrorText(null);
    installUpdate()
      .then(() => {
        if (standalone) {
          getCurrentWindow().close().catch(() => onClose());
        } else {
          onClose();
        }
      })
      .catch((error) => {
        setErrorText(String(error));
        setStage("error");
      });
  };

  const handleSkip = () => {
    skipUpdate(update.version).catch(() => {});
    onClose();
  };

  const handleClose = () => {
    if (busy) return;
    if (standalone) {
      getCurrentWindow().close().catch(() => onClose());
    } else {
      onClose();
    }
  };

  const statusTitle =
    stage === "verifying"
      ? t.updateVerifying
      : stage === "installing"
        ? t.updateInstalling
        : t.updateDownloading.replace("{version}", `v${update.version}`);

  const stepIndex = stage === "downloading" ? 0 : stage === "verifying" ? 1 : stage === "installing" ? 2 : -1;

  const card = (
    <section
      className={standalone ? "update-shell standalone" : "update-shell"}
      role="dialog"
      aria-modal="true"
      aria-labelledby="update-dialog-title"
    >
      <div className="update-topbar" data-tauri-drag-region={standalone ? "" : undefined}>
        <span className="update-eyebrow">{t.updateAvailableEyebrow}</span>
        {!busy ? (
          <button
            type="button"
            className="update-close"
            aria-label={t.updateLater}
            onClick={handleClose}
          >
            <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
              <path d="M2.25 2.25L9.75 9.75M9.75 2.25L2.25 9.75" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
            </svg>
          </button>
        ) : null}
      </div>

      <div className="update-header">
        <div className={busy ? "update-badge active" : "update-badge"} aria-hidden="true">
          <svg width="20" height="20" viewBox="0 0 24 24" fill="none">
            <path
              d="M12 4v11m0 0l-4.5-4.5M12 15l4.5-4.5M5 19h14"
              stroke="currentColor"
              strokeWidth="1.8"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </svg>
        </div>
        <div className="update-heading">
          <h2 id="update-dialog-title">
            {t.updateAvailableTitle.replace("{version}", `v${update.version}`)}
          </h2>
          <p className="update-sub">
            {busy ? statusTitle : t.updateAvailablePrompt}
          </p>
        </div>
      </div>

      <div className="update-meta">
        <span className="update-pill">
          v{update.currentVersion}
          <span className="update-arrow" aria-hidden="true">→</span>
          <strong>v{update.version}</strong>
        </span>
        {update.size > 0 ? <span className="update-pill muted">{formatBytes(update.size)}</span> : null}
        {update.releaseUrl ? (
          <button
            type="button"
            className="update-notes-link"
            onClick={() => void openReleaseNotes(update.releaseUrl).catch(() => {})}
          >
            {t.updateReleaseNotes}
          </button>
        ) : null}
      </div>

      {stage === "prompt" ? (
        <>
          {notes.length > 0 ? (
            <div className="update-notes" tabIndex={0}>
              <ul>
                {notes.map((line, index) => (
                  <li key={index}>{line}</li>
                ))}
              </ul>
            </div>
          ) : null}
          <div className="update-actions">
            <button type="button" className="update-btn-link" onClick={handleSkip}>
              {t.updateSkip}
            </button>
            <div className="update-actions-right">
              <button type="button" className="update-btn-ghost" onClick={handleClose}>
                {t.updateLater}
              </button>
              <button type="button" className="update-btn-primary" onClick={startDownload}>
                {t.updateNow}
              </button>
            </div>
          </div>
        </>
      ) : stage === "error" ? (
        <>
          <div className="update-progress-card error">
            <p className="update-error-title">{t.updateFailed}</p>
            {errorText ? <p className="update-error-detail">{errorText}</p> : null}
          </div>
          <div className="update-actions">
            <span />
            <div className="update-actions-right">
              <button type="button" className="update-btn-ghost" onClick={handleClose}>
                {t.updateLater}
              </button>
              <button type="button" className="update-btn-primary" onClick={startDownload}>
                {t.updateRetry}
              </button>
            </div>
          </div>
        </>
      ) : (
        <div className="update-progress-card">
          <div className="update-steps" aria-label="Progress steps">
            {[t.updateStepDownload, t.updateStepVerify, t.updateStepInstall].map((label, idx) => (
              <span
                key={label}
                className={
                  idx < stepIndex
                    ? "update-step done"
                    : idx === stepIndex
                      ? "update-step current"
                      : "update-step"
                }
              >
                <span className="update-step-dot" aria-hidden="true" />
                {label}
              </span>
            ))}
          </div>

          <div className="update-percent-row">
            <span className="update-percent">{percent}%</span>
            <span className="update-transfer">
              {stage === "installing"
                ? t.updateInstallingHint
                : totalBytes
                  ? `${formatBytes(downloadedBytes)} / ${formatBytes(totalBytes)}${
                      progress?.bytesPerSec ? ` · ${formatSpeed(progress.bytesPerSec)}` : ""
                    }`
                  : formatBytes(downloadedBytes)}
            </span>
          </div>

          <div
            className="update-progress-track"
            role="progressbar"
            aria-valuenow={percent}
            aria-valuemin={0}
            aria-valuemax={100}
          >
            <div
              className={stage === "installing" ? "update-progress-fill pulse" : "update-progress-fill"}
              style={{ width: `${Math.max(percent, stage === "downloading" ? 3 : 100)}%` }}
            />
          </div>
        </div>
      )}
    </section>
  );

  if (standalone) {
    return <div className="update-standalone-root">{card}</div>;
  }

  return (
    <div
      className="update-backdrop"
      onClick={(event) => {
        if (event.target === event.currentTarget && !busy) onClose();
      }}
    >
      {card}
    </div>
  );
}
