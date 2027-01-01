/** What the menu of a phone shows above its words. Square like the marks, and drawn on twice their grid. */
const SIGNS = {
  overview: "M2 2h4.7v4.7H2zM7.7 2h4.6v4.7H7.7zM13.3 2H18v4.7h-4.7zM2 7.7h4.7v4.6H2zM13.3 7.7H18v4.6h-4.7zM2 13.3h4.7V18H2zM7.7 13.3h4.6V18H7.7zM13.3 13.3H18V18h-4.7z",
  recoveries: "M3 4h9V.8L18 6l-6 5.2V8H7v5h10v4H3z",
  recording: "M11.6.8 3.6 11.4h5L7.4 19.2l9-11.6h-5.2z",
  evidence: "M2 2h3v16H2zM6.3 2h3v16h-3zM10.7 2h3v16h-3zM15 2h3v9.5h-3zM15 14h3v4h-3z",
  film: "M2 2h16v16H2zm2 2v12h12V4zm3 3h6v6H7z",
  light: "M6.5 6.5h7v7h-7zM9 1h2v3.4H9zM9 15.6h2V19H9zM1 9h3.4v2H1zM15.6 9H19v2h-3.4zM3 3h2.4v2.4H3zM14.6 3H17v2.4h-2.4zM3 14.6h2.4V17H3zM14.6 14.6H17V17h-2.4z",
  calm: "M1 5h18v2.2H1zM4 9.9h12v2.2H4zM7 14.8h6V17H7z",
};
export const Sign = ({ of }: { of: keyof typeof SIGNS }) => (
  <svg className="sign" viewBox="0 0 20 20" aria-hidden="true"><path fillRule="evenodd" d={SIGNS[of]} /></svg>
);
