import { useEffect, useState } from "react";
import { type Config, type DockUsage, loadDockUsage } from "./config";
import { Card, Row, Toggle } from "./controls";
import { SettingIcon } from "./visuals";
import type { Texts } from "./i18n";

const REFRESH_MS = 4000;

// Things that keep a helper process or a timer alive.
const LIGHT: Partial<Config> = {
  aiUsage: false,
  weather: false,
  accessoryBattery: false,
  dockShimmer: false,
  mascot: false,
  menuBarSystemMonitor: false,
  menuBarMusicVisualizer: false,
  windowPreviews: "never",
};

// Back to the defaults. Weather stays off, it needs a location first.
const FULL: Partial<Config> = {
  aiUsage: true,
  dockShimmer: true,
  menuBarMusicVisualizer: true,
  windowPreviews: "multiple",
};

const isLight = (config: Config) =>
  Object.entries(LIGHT).every(([key, value]) => (config[key as keyof Config] ?? false) === value);

interface OverviewProps {
  t: Texts;
  config: Config;
  version: string;
  update: (patch: Partial<Config>) => void;
}

export function Overview({ t, config, version, update }: OverviewProps) {
  const [usage, setUsage] = useState<DockUsage | null>(null);
  useEffect(() => {
    let alive = true;
    const read = () => {
      if (document.hidden) return;
      loadDockUsage().then((now) => alive && setUsage(now)).catch(() => alive && setUsage(null));
    };
    read();
    const timer = window.setInterval(read, REFRESH_MS);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, []);
  const running = (usage?.processes ?? 0) > 0;

  return (
    <>
      <div className="stats">
        <div className="stat">
          <span>{t.overviewMemory}</span>
          <strong>{running && usage ? `${(usage.bytes / 1024 / 1024).toFixed(1)} MB` : "—"}</strong>
        </div>
        <div className="stat">
          <span>{t.overviewState}</span>
          <strong>{running ? t.overviewRunning : t.overviewStopped}</strong>
        </div>
        <div className="stat">
          <span>{t.overviewVersion}</span>
          <strong>{version || "—"}</strong>
        </div>
      </div>
      <p className="stats-note">{t.overviewMemoryHint}</p>
      <Card>
        <Row icon={<SettingIcon name="magnification" />} label={t.overviewLight} hint={t.overviewLightHint}>
          <Toggle
            label={t.overviewLight}
            checked={isLight(config)}
            onChange={(light) => update(light ? LIGHT : FULL)}
          />
        </Row>
        {config.search?.enabled ? (
          <Row label={`${t.search} — ${t.searchOnDemand}`} hint={t.searchOnDemandHint}>
            <Toggle
              label={t.searchOnDemand}
              checked={config.search.onDemand ?? false}
              onChange={(onDemand) => update({ search: { ...config.search, onDemand } })}
            />
          </Row>
        ) : null}
      </Card>
      <Card title={t.overviewQuick}>
        <Row label={t.dockEnabled} hint={t.dockEnabledHint}>
          <Toggle label={t.dockEnabled} checked={config.dockEnabled ?? true}
            onChange={(dockEnabled) => update({ dockEnabled })} />
        </Row>
        <Row label={t.overviewTopBar} hint={t.overviewTopBarHint}>
          <Toggle label={t.overviewTopBar} checked={config.menuBar}
            onChange={(menuBar) => update({ menuBar })} />
        </Row>
        <Row label={t.overviewNeonLight} hint={t.overviewNeonLightHint}>
          <Toggle label={t.overviewNeonLight} checked={config.lightFollow ?? true}
            onChange={(lightFollow) => update({ lightFollow })} />
        </Row>
        <Row label={t.menuBarNotchOnly} hint={t.menuBarNotchOnlyHint}>
          <Toggle label={t.menuBarNotchOnly} checked={config.menuBarNotchOnly ?? true}
            onChange={(menuBarNotchOnly) => update({ menuBarNotchOnly })} />
        </Row>
        <Row label={t.menuBarNotchPanel} hint={t.menuBarNotchPanelHint}>
          <Toggle label={t.menuBarNotchPanel} checked={config.menuBarNotchPanel ?? true}
            onChange={(menuBarNotchPanel) => update({ menuBarNotchPanel })} />
        </Row>
        <Row label={t.islandHoverExpand} hint={t.islandHoverExpandHint}>
          <Toggle label={t.islandHoverExpand} checked={config.menuBarIslandHoverExpand ?? false}
            onChange={(menuBarIslandHoverExpand) => update({ menuBarIslandHoverExpand })} />
        </Row>
        <Row label={`${t.overviewHoverBottom} (${t.dockHidingAutomatic})`} hint={t.dockHidingAutomaticHint}>
          <Toggle label={t.overviewHoverBottom} checked={config.autoHide}
            onChange={(on) => update({ autoHide: on, smartHide: false })} />
        </Row>
        <Row label={t.magnification} hint={t.magnificationHint}>
          <Toggle label={t.magnification} checked={config.magnification}
            onChange={(magnification) => update({ magnification })} />
        </Row>
        <Row label={t.genie}>
          <Toggle label={t.genie} checked={config.genie} onChange={(genie) => update({ genie })} />
        </Row>
        <Row label={t.dockClock}>
          <Toggle label={t.dockClock} checked={config.dockClock ?? false}
            onChange={(dockClock) => update({ dockClock })} />
        </Row>
      </Card>
    </>
  );
}
