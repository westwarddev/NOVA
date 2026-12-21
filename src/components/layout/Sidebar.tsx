import { PanelLeftClose, PanelLeftOpen } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useId, useMemo, useRef } from "react";
import { isUnderMore, MORE_LABEL, type NavItem, resolveSidebar, sidebarEntry } from "@/app/navigation";
import { MoreIcon } from "@/components/icons";
import { runnable, usePlugins } from "@/features/plugins/api";
import { pluginIcon } from "@/features/plugins/icons";
import { cn } from "@/lib/cn";
import { useSettings } from "@/stores/settings";
import { useUi } from "@/stores/ui";

/** The rail's width: icons alone, or icons with their names (Ctrl+B). */
const RAIL_WIDTH = { slim: 60, wide: 212 } as const;

/**
 * NOVA 2.0: a slim rail of icons floating at the left. The four fixed areas, then "Mehr" (a
 * panel beside the rail with every other section and the plugins' pages), then the settings.
 * Names show on hover; Ctrl+B shows them beside the icons for good. The rail is only as tall
 * as what it holds.
 */
export function Sidebar() {
  const collapsed = useSettings((s) => s.sidebarCollapsed);
  const toggleSidebar = useSettings((s) => s.toggleSidebar);
  const route = useUi((s) => s.route);
  const pluginPage = useUi((s) => s.pluginPage);
  const navigate = useUi((s) => s.navigate);
  const moreOpen = useUi((s) => s.moreOpen);
  const setMoreOpen = useUi((s) => s.setMoreOpen);
  const navOrder = useSettings((s) => s.navOrder);
  const navHidden = useSettings((s) => s.navHidden);
  const groups = useMemo(() => resolveSidebar(navOrder, navHidden), [navOrder, navHidden]);
  const { data: plugins } = usePlugins();
  const pluginPages = (plugins ?? []).filter(runnable).flatMap((plugin) => plugin.pages.map((page) => ({ plugin, page })));
  const rail = useRef<HTMLElement>(null);
  const panelId = useId();
  // Pages reached from Gestalten keep Gestalten lit.
  const entry = sidebarEntry(route);
  const isActive = (item: NavItem) => entry === item.id && pluginPage === null;
  // Where you are, when that is under "Mehr": the button says so.
  const underMore = isUnderMore(route);
  const hereUnderMore = pluginPage ? pluginPages.find(({ plugin, page }) => plugin.id === pluginPage.pluginId && page.id === pluginPage.pageId)?.page.title : groups.more.find((item) => item.id === route)?.label;

  // The panel closes on Escape and on a click anywhere outside the rail.
  useEffect(() => {
    if (!moreOpen) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setMoreOpen(false);
    };
    const onPointer = (event: PointerEvent) => {
      if (rail.current && !rail.current.contains(event.target as Node)) setMoreOpen(false);
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("pointerdown", onPointer);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("pointerdown", onPointer);
    };
  }, [moreOpen, setMoreOpen]);

  const hasMore = groups.more.length > 0 || pluginPages.length > 0;

  return (
    <motion.aside
      ref={rail}
      aria-label="Hauptnavigation"
      data-collapsed={collapsed}
      initial={false}
      animate={{ width: collapsed ? RAIL_WIDTH.slim : RAIL_WIDTH.wide }}
      transition={{ duration: 0.28, ease: [0.22, 1, 0.36, 1] }}
      className="glass relative z-20 mt-1 mb-3 ml-3 flex shrink-0 flex-col self-start rounded-[22px] p-2"
    >
      <nav aria-label="Bereiche">
        <ul className="space-y-1">
          {groups.main.map((item) => (
            <li key={item.id}>
              <NavButton item={item} active={isActive(item)} collapsed={collapsed} onSelect={navigate} />
            </li>
          ))}
        </ul>

        {hasMore && (
          <>
            <Divider />
            <button
              type="button"
              aria-label={hereUnderMore ? `${MORE_LABEL}, gerade: ${hereUnderMore}` : MORE_LABEL}
              aria-haspopup="true"
              aria-expanded={moreOpen}
              aria-controls={panelId}
              data-active={underMore || undefined}
              onClick={() => setMoreOpen(!moreOpen)}
              className={cn(
                "group relative flex h-11 w-full items-center gap-[11px] rounded-[14px] pl-3 text-[13.5px] font-medium transition-colors duration-200",
                underMore || moreOpen ? "text-fg" : "text-fg-muted hover:bg-white/[0.05] hover:text-fg",
              )}
            >
              {underMore && <motion.span layoutId="nav-active-surface" className="glass-pill absolute inset-0 rounded-[14px]" transition={{ type: "spring", stiffness: 520, damping: 42 }} />}
              {moreOpen && !underMore && <span aria-hidden className="absolute inset-0 rounded-[14px] bg-white/[0.06]" />}
              <MoreIcon size={20} aria-hidden className={cn("relative shrink-0 transition-colors", underMore && "icon-on text-accent-text")} />
              <span aria-hidden={collapsed} className={cn("relative truncate transition-opacity duration-200", collapsed && "opacity-0")}>
                {MORE_LABEL}
              </span>
              {collapsed && !moreOpen && <Tooltip>{hereUnderMore ? `${MORE_LABEL} · ${hereUnderMore}` : MORE_LABEL}</Tooltip>}
            </button>
          </>
        )}
      </nav>

      <Divider />
      {groups.footer.map((item) => (
        <NavButton key={item.id} item={item} active={route === item.id} collapsed={collapsed} onSelect={navigate} />
      ))}
      <button
        type="button"
        onClick={toggleSidebar}
        aria-label={collapsed ? "Namen in der Leiste zeigen" : "Leiste schmal machen"}
        title={`${collapsed ? "Namen in der Leiste zeigen" : "Leiste schmal machen"} (Strg+B)`}
        className="mt-1 flex h-8 w-full items-center justify-center rounded-[12px] text-fg-subtle transition-colors hover:bg-white/[0.06] hover:text-fg-muted"
      >
        {collapsed ? <PanelLeftOpen size={15} aria-hidden /> : <PanelLeftClose size={15} aria-hidden />}
      </button>

      {/* Inside the rail's own glass a blur has nothing to blur: the panel is solid, or the page shows through. */}
      <AnimatePresence>
        {moreOpen && hasMore && (
          <motion.div
            id={panelId}
            role="region"
            aria-label={MORE_LABEL}
            initial={{ opacity: 0, x: -8, scale: 0.98 }}
            animate={{ opacity: 1, x: 0, scale: 1 }}
            exit={{ opacity: 0, x: -6, scale: 0.98, transition: { duration: 0.12 } }}
            transition={{ duration: 0.22, ease: [0.22, 1, 0.36, 1] }}
            className="glass-strong !bg-canvas-raised absolute top-0 left-full z-50 ml-3 max-h-[calc(100vh-110px)] w-[248px] origin-top-left overflow-y-auto rounded-[20px] p-2 shadow-[0_24px_60px_-20px_rgb(0_0_0/0.7)]"
          >
            <p className="px-3 pt-1.5 pb-2 text-[11px] font-semibold tracking-[0.16em] text-fg-subtle uppercase">{MORE_LABEL}</p>
            <ul className="space-y-0.5">
              {groups.more.map((item) => (
                <li key={item.id}>
                  <NavButton item={item} active={isActive(item)} collapsed={false} onSelect={navigate} surface="nav-more-surface" />
                </li>
              ))}
            </ul>
            {pluginPages.length > 0 && (
              <>
                <p className="px-3 pt-3 pb-2 text-[11px] font-semibold tracking-[0.16em] text-fg-subtle uppercase">Erweiterungen</p>
                <ul className="space-y-0.5">
                  {pluginPages.map(({ plugin, page }) => (
                    <li key={`${plugin.id}:${page.id}`}>
                      <NavButton
                        item={{ id: "plugins", label: page.title, icon: pluginIcon(plugin), description: plugin.description, group: "more" }}
                        active={route === "plugins" && pluginPage?.pluginId === plugin.id && pluginPage.pageId === page.id}
                        collapsed={false}
                        surface="nav-more-surface"
                        onSelect={() => {
                          useUi.getState().openPluginPage({ pluginId: plugin.id, pageId: page.id });
                          setMoreOpen(false);
                        }}
                      />
                    </li>
                  ))}
                </ul>
              </>
            )}
          </motion.div>
        )}
      </AnimatePresence>
    </motion.aside>
  );
}

function Divider() {
  return <span aria-hidden className="mx-auto my-2 block h-px w-6 bg-white/[0.09]" />;
}

/** The name of an icon in the slim rail, beside it on hover or keyboard focus. */
function Tooltip({ children }: { children: string }) {
  return (
    <span
      role="tooltip"
      className="glass-strong pointer-events-none absolute left-full z-50 ml-3 rounded-[8px] px-2.5 py-1.5 text-[12px] whitespace-nowrap text-fg opacity-0 transition-opacity duration-150 group-hover:opacity-100 group-focus-visible:opacity-100"
    >
      {children}
    </span>
  );
}

interface NavButtonProps {
  item: NavItem;
  active: boolean;
  collapsed: boolean;
  onSelect: (id: NavItem["id"]) => void;
  /** Which moving highlight marks it: the rail's, or the panel's own. */
  surface?: string;
}

function NavButton({ item, active, collapsed, onSelect, surface = "nav-active-surface" }: NavButtonProps) {
  const Icon = item.icon;
  return (
    <button
      type="button"
      onClick={() => onSelect(item.id)}
      aria-current={active ? "page" : undefined}
      aria-label={item.label}
      data-nav={item.id}
      className={cn(
        "group relative flex h-11 w-full items-center gap-[11px] rounded-[14px] pl-3 text-[13.5px] font-medium transition-colors duration-200",
        active ? "text-fg" : "text-fg-muted hover:bg-white/[0.05] hover:text-fg",
      )}
    >
      {active && <motion.span layoutId={surface} className="glass-pill absolute inset-0 rounded-[14px]" transition={{ type: "spring", stiffness: 520, damping: 42 }} />}
      <Icon size={20} strokeWidth={1.9} aria-hidden className={cn("relative shrink-0 transition-colors", active && "icon-on text-accent-text")} />
      <span aria-hidden={collapsed} className={cn("relative truncate pr-2 transition-opacity duration-200", collapsed && "opacity-0")}>
        {item.label}
      </span>
      {collapsed && <Tooltip>{item.label}</Tooltip>}
    </button>
  );
}
