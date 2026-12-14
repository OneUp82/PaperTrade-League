import { t } from "./i18n";

/** Short explanations shown when you hover a key figure. */
export const GLOSSARY: Record<string, string> = {
  open: t("Open: the price of the first trade when the exchange opened today."),
  high: t("The highest price the stock has traded at today."),
  low: t("The lowest price the stock has traded at today."),
  prevClose: t("The closing price of the previous trading day. Today's change is counted from this."),
  volume: t("How many shares have traded today. High volume means many are buying and selling."),
  avgVolume: t("The average number of shares traded per day over the last few months. Compare with today's volume."),
  marketCap: t("Market cap: share price times the number of shares. What the market values the whole company at."),
  pe: t("P/E (price/earnings): the price divided by earnings per share over the last 12 months. A high P/E means the market expects growth, or that the stock is expensive."),
  forwardPe: t("Forward P/E: like P/E, but using the analysts' expected earnings for next year."),
  eps: t("EPS (earnings per share): the company's profit over the last 12 months divided by the number of shares."),
  dividendYield: t("Dividend yield: the yearly dividend as a percentage of the share price."),
  beta: t("Beta: how much the stock swings compared with the market. 1 = like the market, above 1 = bigger swings."),
  week52High: t("The highest price over the last 52 weeks (one year)."),
  week52Low: t("The lowest price over the last 52 weeks (one year)."),
  candles:
    t("Candles: each candle shows one period. The body runs from open to close, the wicks show the high and the low. Green = rose, red = fell."),
  delay: t("Free prices are delayed about 15–20 minutes from most exchanges."),
};
