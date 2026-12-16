"use client";

import { useEffect, useState } from "react";
import useSWR from "swr";
import { useTheme } from "next-themes";
import { useDeviceThemes } from "./MemberThemeRuntime";
import { useLanguage } from "./LanguageProvider";
import { useToast } from "./ToastProvider";
import { apiFetcher, swrKeys } from "@/lib/swr";
import { MEMBER_THEME_CHANGED, memberThemeKey, storeMemberTheme } from "@/lib/member-theme";

type Members = { data: { id: string; name: string }[] };
const labels = {
  "pt-BR": ["Tema por membro", "Escolher membro", "Padrão da conta", "Neste dispositivo, o tema individual vale apenas quando esse membro está sozinho no front.", "Tema individual ativo"],
  en: ["Member themes", "Choose member", "Account default", "On this device, the individual theme applies only when this member fronts alone.", "Individual theme active"],
  es: ["Tema por miembro", "Elegir miembro", "Tema predeterminado", "En este dispositivo el tema individual se aplica solo cuando este miembro está en front sin compañía.", "Tema individual activo"],
};

export function MemberThemeSettings() {
  const { language, t } = useLanguage();
  const [title, choose, fallback, hint, active] = labels[language];
  const { forcedTheme } = useTheme();
  const { showToast } = useToast();
  const { account, themes } = useDeviceThemes();
  const { data, error } = useSWR<Members>(account ? swrKeys.members : null, apiFetcher, { keepPreviousData: false });
  const [selected, setSelected] = useState("");
  const [memberKey, setMemberKey] = useState("");
  const [saving, setSaving] = useState(false);
  const member = data?.data.find((entry) => entry.id === selected);
  useEffect(() => {
    let active = true;
    if (account && selected) memberThemeKey(account, selected).then(
      (key) => { if (active) setMemberKey(key); },
      () => { if (active) setMemberKey(""); },
    );
    return () => { active = false; };
  }, [account, selected]);

  async function change(mode: string) {
    if (!member || !account || saving) return;
    setSaving(true);
    try {
      await storeMemberTheme(window.localStorage, account, member.id, mode === "dark" || mode === "light" ? mode : undefined);
      window.dispatchEvent(new Event(MEMBER_THEME_CHANGED));
    } catch { showToast(t("common.saveError")); }
    finally { setSaving(false); }
  }

  if (!account || error || !data?.data.length) return null;
  const selectClass = "w-full bg-secondary rounded-ios-lg px-3 min-h-12 text-body text-foreground";
  return (
    <section className="flex flex-col gap-2">
      <h2 className="text-footnote font-semibold text-muted-foreground uppercase tracking-wide px-1">{title}</h2>
      <p className="text-footnote text-muted-foreground px-1">{hint}</p>
      <select className={selectClass} aria-label={choose} value={selected} disabled={saving}
        onChange={(e) => { setMemberKey(""); setSelected(e.target.value); }}>
        <option value="">{choose}</option>
        {data.data.map((entry) => <option key={entry.id} value={entry.id}>{entry.name}</option>)}
      </select>
      {member && (
        <select className={selectClass} aria-label={title} disabled={!memberKey || !themes || saving}
          value={themes?.[memberKey] ?? ""} onChange={(e) => void change(e.target.value)}>
          <option value="">{fallback}</option>
          <option value="light">{t("theme.light")}</option>
          <option value="dark">{t("theme.dark")}</option>
        </select>
      )}
      {forcedTheme && <p role="status" className="text-footnote px-1">{active} · {t(forcedTheme === "dark" ? "theme.dark" : "theme.light")}</p>}
    </section>
  );
}
