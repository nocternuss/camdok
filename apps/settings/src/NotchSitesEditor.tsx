import { useState } from "react";
import { DEFAULT_NOTCH_SITES, pickClockTarget, type NotchSite } from "./config";

const ICON_OPTIONS = [
  { value: "web", label: "Web" },
  { value: "video", label: "Video" },
  { value: "music", label: "Music" },
  { value: "search", label: "Search" },
  { value: "chat", label: "Chat" },
  { value: "ai", label: "AI" },
  { value: "code", label: "Code" },
  { value: "terminal", label: "App / CLI" },
  { value: "tool", label: "Tool" },
  { value: "folder", label: "Folder" },
  { value: "mail", label: "Mail" },
] as const;

function cleanSubtitle(target: string): string {
  const trimmed = target.trim();
  if (/^https?:\/\//i.test(trimmed)) {
    return trimmed.replace(/^https?:\/\/(www\.)?/i, "").split("/")[0] || trimmed;
  }
  const parts = trimmed.split(/[\\/]/);
  return parts[parts.length - 1] || trimmed;
}

function normalizeTarget(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "";
  if (/^(https?:\/\/|ms-settings:|shell:|[a-zA-Z]:[\\/]|\\\\)/i.test(trimmed)) {
    return trimmed;
  }
  if (trimmed.includes(".") && !trimmed.includes(" ")) {
    return `https://${trimmed}`;
  }
  return trimmed;
}

function SiteIconGlyph({ icon }: { icon: string }) {
  switch (icon) {
    case "video":
      return (
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <polygon points="8,5 19,12 8,19" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" />
        </svg>
      );
    case "music":
      return (
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path d="M9 18V6l11-2v12" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
          <circle cx="6.5" cy="18" r="2.5" stroke="currentColor" strokeWidth="1.8" />
          <circle cx="17.5" cy="16" r="2.5" stroke="currentColor" strokeWidth="1.8" />
        </svg>
      );
    case "search":
      return (
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <circle cx="11" cy="11" r="6.5" stroke="currentColor" strokeWidth="1.8" />
          <path d="M16 16l4.5 4.5" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
        </svg>
      );
    case "chat":
      return (
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path d="M5 6h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H9l-4 3v-3H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2Z" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" />
        </svg>
      );
    case "code":
      return (
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path d="M8.5 8L4 12l4.5 4M15.5 8L20 12l-4.5 4M13.5 5.5L10.5 18.5" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      );
    case "terminal":
      return (
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path d="M5 7l5 5-5 5M12 17h7" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      );
    case "ai":
      return (
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path d="M12 3l2.2 6.8L21 12l-6.8 2.2L12 21l-2.2-6.8L3 12l6.8-2.2L12 3Z" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" />
        </svg>
      );
    case "folder":
      return (
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path d="M3 7a2 2 0 0 1 2-2h4.5l2 2H19a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7Z" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" />
        </svg>
      );
    case "mail":
      return (
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <rect x="3" y="5" width="18" height="14" rx="2" stroke="currentColor" strokeWidth="1.8" />
          <path d="M4 7l8 6 8-6" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      );
    case "tool":
      return (
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path d="M14.7 6.3a4 4 0 0 0 3 5.7l-7.8 7.8a2 2 0 1 1-2.8-2.8l7.8-7.8a4 4 0 0 0 5.7-3Z" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" />
        </svg>
      );
    default:
      return (
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <circle cx="12" cy="12" r="9" stroke="currentColor" strokeWidth="1.8" />
          <path d="M3 12h18M12 3a13 13 0 0 1 0 18M12 3a13 13 0 0 0 0 18" stroke="currentColor" strokeWidth="1.6" />
        </svg>
      );
  }
}

interface NotchSitesEditorProps {
  sites: NotchSite[];
  appsFilter: string;
  allFilesFilter: string;
  onChange: (next: NotchSite[]) => void;
}

export function NotchSitesEditor({ sites, appsFilter, allFilesFilter, onChange }: NotchSitesEditorProps) {
  const [name, setName] = useState("");
  const [target, setTarget] = useState("");
  const [icon, setIcon] = useState<string>("web");

  const canAdd = sites.length < 5 && name.trim().length > 0 && target.trim().length > 0;

  const addSite = () => {
    if (!canAdd) return;
    const normalized = normalizeTarget(target);
    if (!normalized) return;
    onChange([...sites, { name: name.trim(), target: normalized, icon }]);
    setName("");
    setTarget("");
  };

  const pickApp = () => {
    pickClockTarget(null, appsFilter, allFilesFilter)
      .then((picked) => {
        if (!picked) return;
        setTarget(picked);
        if (!name.trim()) {
          const base = cleanSubtitle(picked).replace(/\.[^.]+$/, "");
          setName(base);
        }
        setIcon("terminal");
      })
      .catch(() => {});
  };

  const removeAt = (index: number) => {
    onChange(sites.filter((_, i) => i !== index));
  };

  return (
    <div className="notch-sites-editor">
      <div className="notch-sites-head">
        <strong>Quick links &amp; tools</strong>
        <span className="notch-sites-count">{sites.length} / 5</span>
      </div>
      <p className="notch-sites-hint">
        Pin up to 5 websites or local apps inside the notch panel. Slot 6 stays as a quick + Add button.
      </p>
      <div className="notch-sites-list">
        {sites.map((site, index) => (
          <div className="notch-site-chip" key={`${site.name}-${index}`}>
            <span className="notch-site-icon">
              <SiteIconGlyph icon={site.icon} />
            </span>
            <div className="notch-site-text">
              <strong>{site.name}</strong>
              <span>{cleanSubtitle(site.target)}</span>
            </div>
            <button
              type="button"
              className="notch-site-remove"
              aria-label={`Remove ${site.name}`}
              onClick={() => removeAt(index)}
            >
              ×
            </button>
          </div>
        ))}
      </div>

      {sites.length < 5 ? (
        <div className="notch-site-form">
          <input
            type="text"
            className="text-input"
            placeholder="Name (e.g. ChatGPT)"
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
          <input
            type="text"
            className="text-input"
            placeholder="URL or app path"
            value={target}
            onChange={(e) => setTarget(e.target.value)}
          />
          <select
            className="notch-site-select"
            aria-label="Icon"
            value={icon}
            onChange={(e) => setIcon(e.target.value)}
          >
            {ICON_OPTIONS.map((opt) => (
              <option key={opt.value} value={opt.value}>{opt.label}</option>
            ))}
          </select>
          <button type="button" className="push" onClick={pickApp}>
            Pick app…
          </button>
          <button
            type="button"
            className="push push-primary"
            disabled={!canAdd}
            onClick={addSite}
          >
            Add
          </button>
        </div>
      ) : null}

      <div className="notch-sites-footer">
        <button
          type="button"
          className="push"
          onClick={() => onChange([...DEFAULT_NOTCH_SITES])}
        >
          Reset defaults
        </button>
      </div>
    </div>
  );
}
