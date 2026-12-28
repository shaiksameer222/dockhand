/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        chrome: "#242121",
        canvas: "#211e1e",
        sidebar: "#2b2727",
        card: "#2c2828",
        cardHover: "#342f2f",
        inspector: "#282424",
        hairline: "#413b3b",
        ubuntu: "#e95420",
        ubuntuHover: "#f06535",
        ok: "#3fb950",
        danger: "#d9483b",
        cyanLine: "#4ea1d3",
        muted: "#9a9390",
        ink: "#f2eeec",
      },
      fontFamily: {
        sans: ["Ubuntu", "Inter", "system-ui", "-apple-system", "sans-serif"],
        mono: ["JetBrains Mono", "Ubuntu Mono", "ui-monospace", "monospace"],
      },
    },
  },
  plugins: [],
};
