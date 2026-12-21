"use client";

import { useState } from "react";
import { useLanguage } from "@/components/providers/LanguageProvider";
import { Button } from "@/components/ui/button";
import {
  friendSharePresets,
  friendSharePresetIds,
  type FriendSharePresetId,
} from "@/lib/friend-visibility";
import {
  defaultFieldVisibilityForLevel,
  type FriendMemberFieldVisibility,
  type FriendMemberVisibility,
} from "@/lib/friends";
import { useShareExpiry } from "@/lib/use-share-expiry";
import { friendCopy, profileFields } from "./copy";

export type ShareSettings = {
  visibility: FriendMemberVisibility;
  fieldVisibility: FriendMemberFieldVisibility;
};
export type SharingMember = ShareSettings & {
  id: string;
  name: string;
  inherited: boolean;
  isArchived: boolean;
  expiresAt: string | null;
};
type Choice = FriendSharePresetId | "custom" | "inherit";

function presetFor(share: ShareSettings): Exclude<Choice, "inherit"> {
  if (share.visibility === "hidden") return "private";
  return (
    friendSharePresetIds.find((id) => {
      const preset = friendSharePresets[id];
      return (
        preset.visibility === share.visibility &&
        profileFields.every(
          (field) =>
            preset.fieldVisibility[field] === share.fieldVisibility[field],
        )
      );
    }) ?? "custom"
  );
}

// The permanent default, a batch of current overrides and one override
// are different operations. Only explicit overrides can have a time limit.
export function sharingRequest(
  target: string,
  choice: Choice,
  fields: FriendMemberFieldVisibility,
  duration: string,
) {
  if (choice === "inherit") {
    if (!target || target === "*" || target === "default")
      throw new Error("Member required");
    return { method: "PUT", body: { memberId: target, inherit: true } };
  }
  const access =
    choice === "custom"
      ? { visibility: "profile", fieldVisibility: { ...fields, notes: false } }
      : { preset: choice };
  if (target === "default")
    return { method: "PUT", body: { scope: "default", ...access } };
  const override = {
    ...access,
    durationHours: choice === "private" || !duration ? null : Number(duration),
  };
  return target === "*"
    ? { method: "PATCH", body: override }
    : { method: "PUT", body: { memberId: target, ...override } };
}

type Props = {
  defaultShare: ShareSettings;
  members: SharingMember[];
  saving: boolean;
  onSave: (request: ReturnType<typeof sharingRequest>) => Promise<boolean>;
};

export function SharingEditor({
  defaultShare,
  members,
  saving,
  onSave,
}: Props) {
  const { t, language } = useLanguage();
  const text = friendCopy(language);
  const [target, setTarget] = useState("default");
  const [choice, setChoice] = useState<Choice | null>(null);
  const [custom, setCustom] = useState<FriendMemberFieldVisibility | null>(
    null,
  );
  const [duration, setDuration] = useState<string | null>(null);
  const active = members.filter((m) => !m.isArchived);
  const current = useShareExpiry(active);
  const selected = active.find((member) => member.id === target);
  const isDefault = target === "default";
  const bulk = target === "*";
  const grant = isDefault
    ? defaultShare
    : selected && (current(selected) ? selected : friendSharePresets.private);
  const currentChoice = selected?.inherited
    ? "inherit"
    : grant
      ? presetFor(grant)
      : null;
  const checked = choice ?? currentChoice;
  const fields =
    custom ??
    grant?.fieldVisibility ??
    defaultFieldVisibilityForLevel("hidden");
  const defaultMode = presetFor(defaultShare);
  const exceptions = active.filter((member) => !member.inherited);
  const temporary = !!selected?.expiresAt && current(selected);
  // Changing a temporary grant must not silently make it permanent.
  const needsDuration =
    temporary &&
    duration === null &&
    checked !== "inherit" &&
    checked !== "private";
  const canSave =
    !needsDuration &&
    !!checked &&
    !saving &&
    (bulk ? active.length > 0 : isDefault || !!selected) &&
    (checked !== currentChoice ||
      (checked === "custom" &&
        grant &&
        profileFields.some(
          (key) => fields[key] !== grant.fieldVisibility[key],
        )) ||
      (!!selected &&
        !selected.inherited &&
        checked !== "private" &&
        (!!duration || (temporary && duration !== null))));
  const choices = {
    private: [t("sharing.hidden"), t("sharing.hiddenDesc")],
    essential: [t("sharing.essential"), t("sharing.essentialDesc")],
    profile: [t("sharing.profile"), t("sharing.profileDesc")],
    full: [t("sharing.full"), t("sharing.fullDesc")],
    custom: [text("custom"), ""],
  };
  const modes: Choice[] = [...friendSharePresetIds, "custom"];
  if (selected) modes.unshift("inherit");
  function reset() {
    setChoice(null);
    setCustom(null);
    setDuration(null);
  }
  async function save() {
    if (!checked || !canSave) return;
    if (await onSave(sharingRequest(target, checked, fields, duration ?? "")))
      reset();
  }
  const selectClass =
    "min-h-12 w-full min-w-0 rounded-ios-md border border-[var(--separator)] bg-secondary px-3 text-body text-foreground";
  return (
    <fieldset
      disabled={saving}
      className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-3"
    >
      <label className="grid min-w-0 gap-1 text-footnote font-semibold">
        {t("sharing.scope")}
        <select
          value={target}
          className={selectClass}
          onChange={(event) => {
            setTarget(event.target.value);
            reset();
          }}
        >
          <option value="default">{text("defaultScope")}</option>
          <option value="*" disabled={!active.length}>
            {t("sharing.all")} ({active.length})
          </option>
          {active.map((member) => (
            <option key={member.id} value={member.id}>
              {member.name}
              {!member.inherited ? " · " + text("exception") : ""}
            </option>
          ))}
        </select>
      </label>
      {isDefault && (
        <div className="grid gap-1 text-footnote text-muted-foreground">
          <p>{text("defaultHelp")}</p>
          {exceptions.length > 0 && (
            <p className="font-semibold">
              {text("exceptions")} · {exceptions.length}
            </p>
          )}
        </div>
      )}
      {bulk && (
        <p className="text-footnote text-muted-foreground">{text("bulk")}</p>
      )}
      {selected &&
        !selected.inherited &&
        selected.expiresAt &&
        current(selected) && (
          <p className="text-footnote text-muted-foreground">
            {t("sharing.until", {
              date: new Date(selected.expiresAt).toLocaleString(language),
            })}
          </p>
        )}
      {(selected || bulk || isDefault) && (
        <fieldset className="min-w-0 divide-y divide-[var(--separator)]">
          <legend className="text-footnote font-semibold">
            {text("permissions")}
          </legend>
          {modes.map((id) => {
            const [label, desc] =
              id === "inherit"
                ? [text("inherit"), choices[defaultMode][0]]
                : choices[id];
            return (
              <label
                key={id}
                className="flex min-h-12 cursor-pointer items-center gap-3 py-2"
              >
                <input
                  type="radio"
                  name="permissions"
                  value={id}
                  className="size-5 shrink-0 accent-ios-blue"
                  checked={checked === id}
                  onChange={() => {
                    setChoice(id);
                    setDuration(null);
                  }}
                />
                <span className="min-w-0 flex-1">
                  <span className="block text-body font-semibold">{label}</span>
                  {desc && (
                    <span className="block text-footnote text-muted-foreground">
                      {desc}
                    </span>
                  )}
                </span>
                {currentChoice === id && (
                  <span className="solara-link text-footnote font-semibold">
                    {text("current")}
                  </span>
                )}
              </label>
            );
          })}
        </fieldset>
      )}
      {checked === "custom" && (
        <div>
          <p className="text-footnote text-muted-foreground">
            {text("customHelp")}
          </p>
          <div className="grid grid-cols-2 gap-x-2">
            {profileFields.map((key) => (
              <label
                key={key}
                className="flex min-h-12 cursor-pointer items-center gap-2 text-subheadline"
              >
                <input
                  type="checkbox"
                  className="size-5 shrink-0 accent-ios-blue"
                  checked={fields[key]}
                  onChange={(event) =>
                    setCustom({ ...fields, [key]: event.target.checked })
                  }
                />
                {text(key)}
              </label>
            ))}
          </div>
        </div>
      )}
      {!isDefault &&
        checked &&
        checked !== "private" &&
        checked !== "inherit" && (
          <label className="grid gap-1 text-footnote font-semibold">
            {t("sharing.duration")}
            <select
              value={needsDuration ? "choose" : (duration ?? "")}
              className={selectClass}
              onChange={(event) => setDuration(event.target.value)}
            >
              {needsDuration && (
                <option disabled value="choose">
                  {text("chooseDuration")}
                </option>
              )}
              <option value="1">{t("sharing.hour")}</option>
              <option value="24">{t("sharing.day")}</option>
              <option value="168">{t("sharing.week")}</option>
              <option value="">{t("sharing.permanent")}</option>
            </select>
          </label>
        )}
      <p className="text-footnote text-muted-foreground">
        {checked === "inherit"
          ? selected?.inherited
            ? null
            : text("inheritHelp")
          : checked && checked !== "private" && checked !== "custom"
            ? text("frontAccess")
            : null}{" "}
        {duration && checked !== "private" && checked !== "inherit"
          ? t("sharing.warning")
          : text("privateNotes")}
      </p>
      <Button
        className="min-h-12 h-auto whitespace-normal py-2"
        disabled={!canSave}
        onClick={() => void save()}
      >
        {isDefault
          ? text("saveDefault")
          : bulk
            ? text("applyAll")
            : checked === "inherit"
              ? text("restore")
              : t("common.save")}
      </Button>
    </fieldset>
  );
}
