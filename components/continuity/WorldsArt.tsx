import { useLanguage } from "@/components/providers/LanguageProvider";
import { panelCopy } from "./WorldsCopy";
import { useState } from "react";
import type { RecordItem } from "./types";
import * as w from "./Worlds.helpers";
import c from "./Worlds.module.css";

export function Stationery({ calendar = false }: { calendar?: boolean }) {
  return (
    <svg width="130" height="92" viewBox="0 0 130 92" aria-hidden>
      <ellipse cx="65" cy="82" rx="44" ry="5" fill="#906ead" opacity=".16" />
      <g
        transform="rotate(-6 65 46)"
        stroke="#685575"
        strokeWidth="1.7"
        strokeLinejoin="round"
        strokeLinecap="round"
      >
        {calendar ? (
          <>
            <rect x="29" y="12" width="71" height="65" rx="8" fill="#fff9ef" />
            <path fill="#d9c7f4" d="M29 31V20q0-8 8-8h55q8 0 8 8v11Z" />
            <path d="M45 7v12m39-12v12" strokeWidth="4" />
            {Array.from({ length: 8 }, (_, i) => (
              <rect
                key={i}
                x={38 + (i % 4) * 15}
                y={40 + Math.floor(i / 4) * 16}
                width="9"
                height="9"
                rx="3"
                stroke="none"
                fill={i === 6 ? "#eb9578" : "#e8dff4"}
              />
            ))}
            <path d="M54 46l4 4 8-11" fill="none" strokeWidth="2.5" />
          </>
        ) : (
          <>
            <path d="M24 36L60 11Q65 8 70 11L106 36V76H24Z" fill="#ab92cc" />
            <rect x="35" y="16" width="60" height="51" rx="4" fill="#fff9ef" />
            <path d="M46 27h31m-31 8h39m-39 8h24" opacity=".6" />
            <path
              d="M24 36l41 24 41-24v36q0 5-5 5H29q-5 0-5-5Z"
              fill="#e4d6f6"
            />
            <path d="M26 76l35-23q4-3 8 0l35 23" fill="#cdc0ef" />
            <path
              d="M65 64C44 51 60 43 65 50C70 43 86 51 65 64Z"
              fill="#f29386"
            />
          </>
        )}
      </g>
      <path
        d="M113 14q0 8 8 8-8 0-8 8 0-8-8-8 8 0 8-8M16 42q0 6 6 6-6 0-6 6 0-6-6-6 6 0 6-6"
        fill="#e6a335"
      />
    </svg>
  );
}

export function Constellation({
  members,
  relationships,
  frontIds,
  select,
}: {
  members: w.Member[];
  relationships: RecordItem[];
  frontIds: string[];
  select: (id: string) => void;
}) {
  const { language } = useLanguage();
  const tr = panelCopy(language);

  // Keep the touch targets spaced out for larger systems. Move the chosen
  // member's direct connections into view first, ahead of unrelated stars.
  const [focus, setFocus] = useState("");
  const [page, setPage] = useState(0);
  const paged = members.length > 8;
  const center = members.find((m) => m.id === focus) ?? members[0];
  const direct = new Set(
    relationships.flatMap((r) => {
      const ids = w.extraStringArray(r.extra, "members");
      return ids.includes(center?.id) ? ids : [];
    }),
  );
  const others = members
    .filter((m) => m !== center)
    .sort((a, b) => Number(direct.has(b.id)) - Number(direct.has(a.id)));
  const pages = Math.ceil(others.length / 7);
  const current = Math.min(page, Math.max(0, pages - 1));
  const visible = paged
    ? [center, ...others.slice(current * 7, current * 7 + 7)]
    : members;
  const size = 360;
  const map = w.buildConstellation(
    visible,
    relationships,
    frontIds,
    size,
    size * 0.7,
  );
  return (
    <>
      {paged && (
        <label>
          {tr("viewBonds")}
          <select
            value={center.id}
            onChange={(e) => {
              setFocus(e.target.value);
              setPage(0);
            }}
          >
            {members.map((m) => (
              <option value={m.id} key={m.id}>
                {m.name}
              </option>
            ))}
          </select>
        </label>
      )}
      <div className={c.sky}>
        <div
          style={{ minWidth: visible.length > 6 ? size : undefined }}
          className={c.stars}
        >
          <svg aria-hidden viewBox={"0 0 " + size + " " + size * 0.7}>
            {Array.from({ length: 95 }, (_, i) => (
              <circle
                key={i}
                cx={(((i * 73) % 97) / 97) * size}
                cy={(((i * i * 41) % 101) / 101) * size * 0.7}
                r={i % 3 === 0 ? 1.3 : 0.6}
                fill="#fff"
                opacity={0.2 + (i % 5) * 0.14}
              />
            ))}
            <path
              d="M39 43a20 20 0 0 1-21-30a17 17 0 1 0 21 30"
              fill="#f7deab"
            />
            <path
              d="M0 234Q40 219 83 237T177 235T280 240T360 225V252H0Z"
              fill="#9386ad"
              opacity=".18"
            />
            <path
              d="M0 232Q50 248 119 241T245 240T360 231V252H0Z"
              fill="#131a33"
              opacity=".55"
            />
            <path
              d="M262 35l50 -21"
              stroke="#fee8c0"
              strokeWidth=".6"
              strokeLinecap="round"
              opacity=".52"
            />
            <path d="M262 30q0 5 5 5-5 0-5 5 0-5-5-5 5 0 5-5" fill="#ffeac7" />
            {map.edges.map((edge) => (
              <polyline
                key={edge.id}
                points={edge.points.map((p) => p.x + "," + p.y).join(" ")}
                stroke="#fcebc7"
                strokeDasharray="3 3"
                strokeWidth="1.6"
                fill="none"
              />
            ))}
          </svg>
          {map.nodes.length === 0 && <p>{tr("starsPrompt")}</p>}
          {map.nodes.map((node) => (
            <button
              key={node.id}
              type="button"
              style={{
                left: (node.x / size) * 100 + "%",
                top: (node.y / (size * 0.7)) * 100 + "%",
              }}
              onClick={() => select(node.id)}
              aria-label={tr("profileOf") + " " + node.name}
            >
              <svg aria-hidden width="34" height="34" viewBox="0 0 40 40">
                <circle
                  cx="20"
                  cy="20"
                  r="19"
                  opacity=".35"
                  fill={node.color}
                />
                <path
                  d="M20 3Q22 18 36 20Q22 22 20 37Q18 22 4 20Q18 18 20 3"
                  fill={node.fronting ? "#ffd985" : "#fff"}
                />
              </svg>
              <span>{node.name}</span>
            </button>
          ))}
        </div>
      </div>
      {paged && (
        <div className={c.pager}>
          <button disabled={current === 0} onClick={() => setPage(current - 1)}>
            {tr("previous")}
          </button>
          <span aria-live="polite">
            {current + 1} {tr("of")} {pages}
          </span>
          <button
            disabled={current + 1 >= pages}
            onClick={() => setPage(current + 1)}
          >
            {tr("next")}
          </button>
        </div>
      )}
    </>
  );
}

export function Blossom({
  flower,
  color,
}: {
  flower: w.FlowerKind;
  color: string;
}) {
  const fill = w.flowerColor(color);
  const petals = flower === "sunflower" ? 15 : flower === "rose" ? 5 : 9;
  return (
    <svg className={c.flower} viewBox="0 0 60 90" aria-hidden>
      <path
        d="M30 27Q24 49 34 85"
        stroke="#598855"
        strokeWidth="3"
        fill="none"
      />
      <path
        d="M30 68Q8 68 6 48Q29 50 30 68M29 58Q30 36 53 41Q47 60 29 58"
        fill="#709656"
      />
      {flower === "tulip" ? (
        <path
          fill={fill}
          d="M12 10L23 17L30 5L36 17L48 10Q48 44 30 41Q11 42 12 10"
        />
      ) : flower === "lavender" ? (
        Array.from({ length: 8 }, (_, i) => (
          <ellipse
            key={i}
            cx={i % 2 ? 26 : 33}
            cy={6 + i * 4}
            rx="5"
            ry="6"
            fill={fill}
          />
        ))
      ) : flower === "sprout" ? (
        <path
          fill={fill}
          d="M30 39Q9 34 12 17Q32 21 30 39Q31 11 51 13Q53 38 30 39"
        />
      ) : (
        <>
          {Array.from({ length: petals }, (_, i) => (
            <ellipse
              key={i}
              cx={30}
              cy={13}
              rx={flower === "rose" ? 12 : 4.5}
              ry={12}
              transform={"rotate(" + (i * 360) / petals + " 30 26)"}
              fill={fill}
              stroke="#fff"
              strokeOpacity=".45"
            />
          ))}
          <circle
            cx="30"
            cy="26"
            r={flower === "sunflower" ? 13 : 8}
            fill={flower === "sunflower" ? "#70442b" : "#f4bd44"}
          />
        </>
      )}
    </svg>
  );
}
export function Garden({ items }: { items: RecordItem[] }) {
  const plants = items.slice(0, 30);
  const spots = w.plantLayout(plants);
  const columns = Math.max(1, Math.min(5, spots.length));
  return (
    <div className={c.garden}>
      <svg aria-hidden viewBox="0 0 360 176" preserveAspectRatio="none">
        <path
          d="M17 34q7-9 16-6q6-19 24-9q9 4 8 10q16-4 22 5Z M196 53q4-7 11-5q9-16 22 0q10-3 16 5Z"
          fill="#fffdf3"
          opacity=".72"
        />
        <path
          d="M111 46q5-2 9 3q3-4 8-4m-34 7q4-2 6 2q3-3 6-3"
          fill="none"
          stroke="#746e65"
          strokeWidth="1.3"
          strokeLinecap="round"
        />
        <path d="M0 114 Q70 32 180 94T360 79V176H0" fill="#b2cf99" />
        <path d="M0 117Q80 154 200 98T360 114V176H0" fill="#95b77a" />
        <path d="M0 137Q80 110 200 139T360 137V176H0" fill="#7d9f61" />
        {Array.from({ length: 48 }, (_, i) => (
          <g
            key={i}
            transform={
              "translate(" +
              ((i * 71) % 360) +
              " " +
              (122 + ((i * i * 17) % 52)) +
              ")"
            }
          >
            <path
              d="M-3 -5L0 1L3 -4"
              stroke={i % 2 ? "#668b54" : "#bbd590"}
              strokeWidth="1.4"
              strokeLinecap="round"
              fill="none"
            />
            {i % 4 === 1 && <circle cy="-4" r="1.8" fill="#fff0b0" />}
          </g>
        ))}
      </svg>
      <div
        className={c.bed}
        style={{
          gridTemplateColumns: "repeat(" + columns + ", minmax(0,1fr))",
        }}
      >
        {spots.map((spot, i) => (
          <a
            key={spot.id}
            href={"#registro-" + spot.id}
            aria-label={plants[i].title}
          >
            <span
              style={{
                transform:
                  "translateY(" +
                  Math.round((spot.y - 60) / 3) +
                  "px) rotate(" +
                  spot.tilt +
                  "deg) scale(" +
                  spot.scale +
                  ")",
              }}
            >
              <Blossom
                flower={w.flowerKind(plants[i].extra.flower)}
                color={w.flowerColor(plants[i].extra.color)}
              />
            </span>
          </a>
        ))}
      </div>
    </div>
  );
}
