/** A small, decorative echo of the rays on Solara's app icon. */
export function Sunrise({ className }: { className: string }) {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 240 84"
      fill="none"
      className={`solara-sunrise ${className}`}
    >
      <g className="solara-sun" fill="var(--sun-ink)">
        <path d="M120 46a22 22 0 1 1 44 0q-10 2-21 7Z" />
        <path
          d="M142 15V4m-12 13-3-7m-7 14-8-8m1 18-7-3m48-14 3-7m7 14 8-8m-1 18 7-3"
          stroke="currentColor" strokeWidth="2.4" strokeLinecap="round"
        />
      </g>
      <g stroke="currentColor" strokeLinecap="round" strokeWidth="1.6">
        <path opacity=".65" d="M12 69Q79 29 135 51T231 62" />
        <path d="M46 76C108 76 148 21 226 47" />
        <path opacity=".45" d="M91 78Q142 53 173 53M193 77q12 0 24-4" />
        <path d="M62 21q6-1 10 5 2-7 10-8M44 33q5 0 7 4 2-5 7-5" />
      </g>
    </svg>
  );
}
