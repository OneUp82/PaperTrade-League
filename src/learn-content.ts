// The Learn pages in English. A language pack can replace any part of this with its own
// "learn" object in the same shape (see addons/src/lang-no.json).

import type { PatternId } from "./patterns";

export interface Lesson {
  title: string;
  body: string[];
  example?: string;
  remember?: string;
}

export interface Term {
  term: string;
  text: string;
  example?: string;
  warn?: string;
}

/** One part of the app: what it does, where it is, and a small exercise. */
export interface Guide {
  title: string;
  where: string;
  body: string[];
  tryIt?: string;
}

export type SectionId = "app" | "start" | "candles" | "glossary" | "slang" | "risk" | "norway";

export interface LearnContent {
  /** Title and subtitle of each section. A section without an entry is not shown. */
  sections: Partial<Record<SectionId, [string, string]>>;
  start: Lesson[];
  risk: Lesson[];
  /** Local market, accounts and costs. Only language packs for a country have it. */
  norway: Lesson[];
  glossary: Term[];
  slang: Term[];
  guide: [string, Guide[]][];
  patternDetail: Record<PatternId, string>;
}

export const EN: LearnContent = {
  sections: {
    app: ["About the app", "Everything the app can do, and where to find it"],
    start: ["Start here", "The basics of stocks"],
    candles: ["Read the chart", "Candlesticks and patterns"],
    glossary: ["Glossary", "Terms from A to Z"],
    slang: ["Market slang", "What traders and stock students actually say"],
    risk: ["Risk and psychology", "What separates winners from losers"],
  },

  start: [
    {
      title: "What is a stock?",
      body: [
        "A stock (or share) is a small piece of ownership in a company. Own one Apple share and you own a tiny bit of Apple: its products, offices and profits.",
        "Companies sell shares to raise money to grow. After that, the shares are traded between investors on the stock exchange, and the company is not part of those trades.",
      ],
      example: "If a company has 1 billion shares and one share costs $50, the whole company is valued at $50 billion. That is called the market cap.",
      remember: "When you buy a stock, you buy part of a business, not a lottery ticket.",
    },
    {
      title: "Why does the price go up and down?",
      body: [
        "The price is simply the last price someone was willing to trade at. If more people want to buy than sell, buyers must offer more and the price rises. If there are more sellers, it falls.",
        "What moves buyers and sellers is expectations: how much does the market think the company will earn in the future? That is why a stock can fall even when the company earns a lot, if it earned less than the market expected.",
        "Big drivers are quarterly reports, news, interest rates, oil prices, currencies and the general mood in the market.",
      ],
      example: "Turn on “News” above the chart and see how the price reacted in the hours after a big story. Often the price moved before the news, because the market already expected it.",
      remember: "Stocks trade on expectations about the future, not on how things went last year.",
    },
    {
      title: "How do you make money on stocks?",
      body: [
        "In two ways: capital gains (you sell for more than you paid) and dividends (the company pays part of its profit to the owners, often every quarter or year).",
        "Over long periods the stock market has risen on average, because companies as a whole earn more and more. But single years can be very bad, and single stocks can go to zero.",
      ],
      example: "The S&P 500 has historically returned around 10% a year on average over long periods, but it fell about 50% both in 2000–2002 and in 2008–2009.",
      remember: "The average is pretty. The road there is bumpy.",
    },
    {
      title: "Exchanges, opening hours and delay",
      body: [
        "Each exchange has its own opening hours. New York trades 9:30–16:00 New York time, London 8:00–16:30 London time, and Tokyo while Europe sleeps. Crypto trades around the clock, every day.",
        "The prices in the app are free, and therefore delayed by about 15–20 minutes from most exchanges. That matters little when you are learning and following stocks over days and weeks.",
        "In the US there is also trading before the open (pre-market) and after the close (after hours). In the 1-day chart it shows as shaded areas.",
      ],
      remember: "The green dot next to each stock shows whether its exchange is open right now.",
    },
    {
      title: "Indices and index funds",
      body: [
        "An index measures how a whole group of stocks is doing. The S&P 500 holds the 500 largest US companies, the Nasdaq is dominated by tech, and OSEBX is the main index of the Oslo exchange.",
        "You cannot buy an index directly, but you can buy an index fund or an ETF that owns all the stocks in it. That gives a lot of spread for little money.",
        "Most professional fund managers fail to beat the index over time after costs. It is one of the most important things to know as a new investor.",
      ],
      remember: "Always compare yourself with the index. If you do not beat it, you could just as well have bought an index fund.",
    },
    {
      title: "Crypto is something else",
      body: [
        "Cryptocurrencies such as Bitcoin and Ethereum are not ownership in a company. There are no profits or dividends, so the price is driven almost only by supply, demand and belief in the future.",
        "Crypto therefore swings much more than stocks. Falls of 50–80% have happened several times. Stick to the large, established ones, and avoid “memecoins” and unknown projects.",
      ],
      remember: "Crypto can rise a lot, but it can also fall a lot in a short time.",
    },
  ],

  risk: [
    {
      title: "Spread the risk (diversification)",
      body: [
        "With everything in one stock, one bad quarter can ruin it all. With 10–20 stocks in different industries and countries, a single mistake matters much less.",
        "Spreading is also about industries: ten oil stocks are almost like one big oil stock, because they all follow the oil price.",
      ],
      remember: "Do not put all your eggs in one basket, and not ten baskets on the same truck either.",
    },
    {
      title: "Time horizon",
      body: [
        "Over one day, the stock market is almost like flipping a coin. Over 10–20 years it has historically been one of the best places for savings.",
        "Money you need soon (a home, studies, a buffer) should not be in stocks, because you might be forced to sell right after a fall.",
      ],
      remember: "Only invest money you do not need for the next few years.",
    },
    {
      title: "Psychology: your own enemies",
      body: [
        "FOMO (fear of missing out) makes people buy after a stock has already risen a lot. Loss aversion makes us hold losers too long and sell winners too early.",
        "Confirmation bias: we prefer reading news that says we are right. Deliberately read the counterarguments before you buy.",
        "A simple rule: write down why you are buying, and what must happen for you to have been wrong. Then you sell on a plan, not on panic.",
      ],
      remember: "The biggest risk is often not the market, but what you yourself do when it swings.",
    },
    {
      title: "Monthly saving (dollar-cost averaging)",
      body: [
        "If you buy for the same amount every month, you automatically get more shares when the price is low and fewer when it is high. Then you do not need to hit the “right” moment.",
      ],
      remember: "Time in the market beats timing the market.",
    },
    {
      title: "Leverage and short selling: extra dangerous",
      body: [
        "With leverage (borrowed money or leveraged products), both gains and losses get bigger. A 10% fall can become a loss of 50% or more.",
        "Short selling means profiting when a stock falls. The loss is in theory unlimited, because a stock can rise without limit. Professionals use it, but it is not for beginners.",
      ],
      remember: "Learn to walk before you run. The practice game does not let you short yet, on purpose.",
    },
  ],

  norway: [],

  glossary: [
    { term: "All-time high (ATH)", text: "The highest price a stock has ever had." },
    { term: "Analyst and price target", text: "Analysts at banks estimate what a stock will be worth in 12 months. Useful to read, but they are often wrong." },
    { term: "Bear market", text: "A market that falls over time, often defined as a 20% fall from the top. The bear swipes down with its paw." },
    { term: "Beta", text: "How much the stock swings compared with the market. A beta of 1.5 means it swings 50% more than the index on average." },
    { term: "Bid and ask (spread)", text: "The bid is what buyers will pay, the ask what sellers want. The gap is called the spread. Narrow spreads mean good liquidity." },
    { term: "Brokerage fee (commission)", text: "The fee the broker charges for each trade." },
    { term: "Buyback", text: "When a company buys its own shares. Each remaining share then owns a little more of the company." },
    { term: "Bull market", text: "A market that rises over time. The bull thrusts upward with its horns." },
    { term: "Currency risk", text: "When you buy foreign stocks, you also gain or lose on the exchange rate between that currency and your own." },
    { term: "Cyclical stock", text: "Companies that do well when the economy does well, and badly in downturns, such as shipping, cars and commodities." },
    { term: "Defensive stock", text: "Companies that sell things people need anyway, such as food, power and medicine. They often fall less in downturns." },
    { term: "Diversification", text: "Spreading your money across many stocks, industries and countries, so one mistake matters less." },
    { term: "Dividend", text: "Money the company pays its owners out of its profit." },
    { term: "Dividend yield", text: "The yearly dividend as a percentage of the price. 5% means 5 a year for every 100 invested." },
    { term: "EPS", text: "Earnings per share: profit divided by the number of shares. Used to work out P/E." },
    { term: "ETF / index fund", text: "A fund that follows an index and trades like a stock. Cheap and broadly spread." },
    { term: "Ex-dividend date", text: "The day the stock trades without the right to the next dividend. The price then typically falls by about the size of the dividend." },
    { term: "FOMO", text: "Fear of missing out. The temptation to buy something only because it has risen a lot." },
    { term: "Futures", text: "Contracts to buy or sell something, such as oil or gold, at a fixed price on a future date. The commodity prices in the app are futures." },
    { term: "Guidance", text: "The company's own estimate of the future. Changed guidance often moves the price more than the result itself." },
    { term: "Index", text: "A measure of how a group of stocks does together, for example the S&P 500 or OSEBX." },
    { term: "Interest rates and stocks", text: "Higher rates make saving in the bank more tempting and loans more expensive, so stocks, especially growth companies, often fall when rates rise." },
    { term: "IPO (listing)", text: "When a company sells shares to the public for the first time and starts trading on the exchange." },
    { term: "Leverage", text: "Investing with borrowed money. Magnifies both gains and losses." },
    { term: "Margin call", text: "When the shares you have borrowed against fall so far that the broker demands money back. If you cannot pay, the broker sells shares for you. Try it in the practice game under “Borrow”." },
    { term: "Limit order", text: "An order with a maximum price (buy) or minimum price (sell). It only fills if the price reaches the limit. Available in the practice game as “Limit order”." },
    { term: "Liquidity", text: "How easy it is to buy and sell without moving the price. Large companies have high liquidity, small ones often low." },
    { term: "Long", text: "Owning a stock because you think it will rise. The usual way." },
    { term: "Market cap", text: "The price times the number of shares. What the market values the whole company at." },
    { term: "Market order", text: "An order that fills right away at the best available price. In the practice game it gets the exchange's price for the minute you placed it." },
    { term: "Moving average", text: "The average price over, for example, the last 50 or 200 days. Used to see the trend without the noise." },
    { term: "P/E", text: "Price divided by earnings per share. A P/E of 20 means you pay 20 for every 1 the company earns in a year." },
    { term: "Pre-market and after hours", text: "Trading before and after normal opening hours, mostly in the US. Often low volume and big jumps." },
    { term: "Quarterly report", text: "Accounts the company presents every three months. Often the days with the biggest price moves." },
    { term: "RSI", text: "Relative Strength Index, 0–100. Above 70 the stock is seen as “overbought”, below 30 as “oversold”. A hint, not an answer." },
    { term: "Sector", text: "The industry a company belongs to, for example energy, finance or technology." },
    { term: "Share issue (dilution)", text: "When the company creates new shares to raise money. Existing owners get a smaller share, and the price often falls." },
    { term: "Short / short selling", text: "Borrowing a stock, selling it, and hoping to buy it back cheaper. Profits from falls, but has unlimited risk of loss." },
    { term: "Short squeeze", text: "When a heavily shorted stock rises and short sellers must buy back in panic, so the price shoots up even more." },
    { term: "Split", text: "Each share is divided into several, for example 1 becomes 10. The value you own does not change, only the number and the price." },
    { term: "Stock", text: "A share of ownership in a company. Gives a right to part of the profit (dividends) and a vote at the annual meeting." },
    { term: "Stop-loss", text: "An order that sells automatically if the price falls below a level. Limits losses, but can be triggered by short dips." },
    { term: "Support and resistance", text: "Price levels where the stock has turned before. Many watch them, so they often work for a while." },
    { term: "Takeover", text: "When one company buys another. The target's price often jumps toward the offer price." },
    { term: "Volatility", text: "How much the price swings. High volatility means bigger opportunities, but also bigger risk." },
    { term: "Volume", text: "How many shares have traded. Big price moves on high volume are seen as stronger signals." },
  ],

  slang: [
    { term: "Long / going long", text: "Owning the stock because you think it will go up. The usual way.", example: "“I'm long Apple” means they own Apple shares." },
    { term: "Short / shorting", text: "Profiting when a stock falls: you borrow the stock, sell it, and buy it back cheaper later.", warn: "The loss can in theory be unlimited, because a stock can rise without a ceiling." },
    { term: "Short squeeze", text: "When a stock many have shorted rises, and the short sellers must buy back in panic. That pushes the price even higher.", example: "GameStop in January 2021 is the best-known example." },
    { term: "Bull and bear", text: "A bull believes in a rise, a bear in a fall. “Bullish” and “bearish” mean positive and negative." },
    { term: "Bull trap / bear trap", text: "A false signal. The price seems to turn, but carries on in the old direction and fools those who traded on the turn." },
    { term: "Buy the dip", text: "Buying after the price has fallen, believing it will come back.", warn: "Works in a rising market, but can be expensive if the fall has a good reason." },
    { term: "Catching a falling knife", text: "Buying a stock in free fall. You risk “cutting yourself” if it keeps going down.", example: "“I'll wait until it calms down, I don't want to catch a falling knife.”" },
    { term: "Dead cat bounce", text: "A short jump up after a big fall, before the price falls further. Even a dead cat bounces a little if it falls from high enough." },
    { term: "FOMO", text: "Fear of missing out. Makes people buy after the price has already risen a lot.", warn: "One of the most common reasons beginners buy at the top." },
    { term: "FUD", text: "Fear, uncertainty and doubt. Used about negative rumours, often to brush off criticism.", warn: "Sometimes “FUD” is actually good criticism. Check the facts." },
    { term: "HODL", text: "A misspelt “hold” from a crypto forum, now an expression for holding on to an investment whatever happens." },
    { term: "Diamond hands / paper hands", text: "Diamond hands hold through big swings. Paper hands sell at the first fall." },
    { term: "Bagholder", text: "Someone left holding a stock that has fallen a lot, waiting for it to come back.", example: "“I'm a bagholder in that rocket stock from 2021.”" },
    { term: "To the moon", text: "A stock that rises wildly in a short time, often driven more by mood than by numbers.", warn: "What goes up like a rocket often comes down like a stone." },
    { term: "Pump and dump", text: "An illegal trick: someone buys a small stock, hypes it up, and sells to those who jump on.", warn: "Tips about “the next rocket” from strangers online are a classic sign." },
    { term: "Meme stock", text: "A stock that rises because of hype on social media, not because of its results." },
    { term: "Whale", text: "A big investor who can move the price with their trades." },
    { term: "Blue chip", text: "Large, solid and well-established companies, such as Apple, Microsoft or Johnson & Johnson. The name comes from the most valuable chips in poker." },
    { term: "Penny stock", text: "Very cheap shares in small companies. They swing wildly and are easy to manipulate." },
    { term: "Tenbagger", text: "A stock that has become worth ten times as much. The expression comes from the investor Peter Lynch." },
    { term: "Cash cow", text: "A company with steady income that pays a lot in dividends, but does not grow much." },
    { term: "Growth vs value", text: "Growth stocks are companies that grow fast and are often expensive (high P/E). Value stocks are cheap compared with what they earn." },
    { term: "Priced in", text: "When the price has already taken a piece of news into account before it came.", example: "“The rate hike was priced in, so the market barely reacted.”" },
    { term: "Beat / miss", text: "Whether a company delivered better (beat) or worse (miss) results than analysts expected. This often decides the price reaction more than the number itself." },
    { term: "Guidance", text: "What the company itself says about the future. Weak guidance can sink the price even if the quarter was good." },
    { term: "Earnings season", text: "The weeks when most companies present quarterly figures. Prices swing extra then." },
    { term: "Gap up / gap down", text: "When the price opens far above or below yesterday's close, leaving a hole in the chart. Often happens after news that came overnight." },
    { term: "Support and resistance", text: "Price levels where the stock has often turned before. Support is a “floor” under the price, resistance a “ceiling” above it." },
    { term: "Breakout", text: "When the price breaks through a resistance or a clear level, often on high volume." },
    { term: "ATH", text: "All-time high, the highest price the stock has ever had." },
    { term: "Correction and crash", text: "A correction is a fall of around 10%. A crash is a sudden, big fall, as in 2008 and March 2020." },
    { term: "Risk on / risk off", text: "Risk on: investors dare to take risk, and growth stocks and crypto rise. Risk off: they flee to safety such as government bonds, gold and big solid companies." },
    { term: "Don't fight the Fed", text: "Do not go against the central bank. When rates are cut, stocks often rise, and the other way round." },
    { term: "The trend is your friend", text: "Follow the trend. A rising stock tends to keep rising, until it doesn't." },
    { term: "Sell in May and go away", text: "An old market saying that summer is weak. The statistics behind it are weak and vary a lot." },
    { term: "Santa rally", text: "The tendency for markets to rise toward the end of December." },
    { term: "Averaging down", text: "Buying more shares after the price has fallen, so your average price gets lower.", warn: "Sensible in a good company, dangerous in a bad one. Ask yourself why it fell." },
    { term: "Dollar-cost averaging (DCA)", text: "Buying for the same amount every month, whatever the price. Then you buy more when it is cheap and less when it is expensive." },
    { term: "Stop loss / take profit", text: "An order that sells automatically if the price falls to a level (stop loss) or rises to a target (take profit)." },
    { term: "Day trader and swing trader", text: "A day trader buys and sells on the same day. A swing trader holds for days or weeks. Most day traders lose money over time." },
    { term: "Buy and hold", text: "Buying good companies or funds and keeping them for many years. Historically one of the most profitable strategies for ordinary people." },
    { term: "Insider buying", text: "When managers or board members buy shares in their own company. It must be reported to the exchange, and is often seen as a good sign." },
    { term: "Share issue and dilution", text: "A share issue is when the company creates and sells new shares. It gives the company money, but your ownership gets smaller (dilution), and the price often falls." },
    { term: "Rotation", text: "When money moves from one sector to another, for example from tech to energy." },
    { term: "YOLO", text: "You only live once. Used about betting everything on one stock or one bet.", warn: "Feel free to do it in the practice game, never with real savings." },
  ],

  guide: [
    ["Getting started", [
      {
        title: "The screen in 30 seconds",
        where: "At the top: Market · Heatmap · Practice game · Learn",
        body: [
          "The app has four views. “Market” is home: the list of stocks on the left, the chart in the middle and news on the right. “Heatmap” shows the whole market at a glance. “Practice game” lets you trade with play money. “Learn” is where you are now.",
          "At the top right you see how many exchanges are open, and the search field. Once you have traded in the practice game, you also see what your portfolio is worth.",
        ],
        tryIt: "Click through the four views once, just to see where things are.",
      },
      {
        title: "No account, no keys",
        where: "Applies to the whole app",
        body: [
          "You need no account, e-mail or API key. Everything you fetch is saved on your computer, so the app also works offline. Then you see the last saved price, clearly marked as old.",
        ],
      },
      {
        title: "Language and add-ons",
        where: "Top right: “Add-ons” and the language menu",
        body: [
          "The app is in English. Other languages, and news from other countries, are add-ons you install from “Add-ons”. Install a language, then choose it in the language menu.",
          "Add-ons contain only text and settings, never programs. The app checks that each one is signed by the PaperTrade League publisher before it is installed, so nobody can slip in a changed copy.",
        ],
      },
    ]],
    ["Market and lists", [
      {
        title: "Choose a list",
        where: "Market → the button at the top of the left column",
        body: [
          "Click the list name (for example “USA”) to switch list. The lists are grouped into markets, sectors, commodities and currencies, and your own lists. The number after each list is how many stocks it has.",
          "“+ New list” makes a list of your own. With “⋯” next to the list name you can rename or delete your own lists.",
        ],
        tryIt: "Open the list “Oil & gas”, then “Renewable energy”. Which sector is doing best today?",
      },
      {
        title: "Green and red dots: who is open?",
        where: "Top right, in the list menu and in front of the list name",
        body: [
          "A green dot means the exchange is open and you can trade there now. Red means closed. The button at the top right shows how many exchanges are open. Click it to see them all, with when they close or open, in your own time zone.",
          "In the list menu each list gets a green dot if at least one of its stocks can be traded now. Crypto is always open. The app also notices holidays: if the exchange is closed although the clock says open, it says “holiday”.",
          "The small dot in front of each stock in the list says the same for that stock. Yellow means trading before or after market hours.",
        ],
        tryIt: "Click the exchanges button at the top. Which exchange opens first tomorrow morning?",
      },
      {
        title: "Sort the list",
        where: "Under the list name: “My order”",
        body: [
          "Choose “A–Z” for alphabetical, “Most up today” for today's winners at the top, or “Most down today” for those that fell the most. “My order” is your own order, and then you can drag the stocks up and down with the mouse.",
          "The choice is remembered, also when you switch list.",
        ],
        tryIt: "Sort “USA” by “Most down today”. Is there news that explains the fall of the one at the top?",
      },
      {
        title: "Winners and losers",
        where: "The list menu → “Winners and losers” (at the top)",
        body: [
          "Shows today's biggest moves in Oslo, the USA, Europe, Asia or crypto. “All of USA” looks at the whole US market. The others rank the stocks in the app's built-in lists.",
        ],
        tryIt: "Look at today's biggest loser. Is the fall big because the company is small, or has something happened?",
      },
      {
        title: "Search and add",
        where: "The search field at the top right",
        body: [
          "Type the name or the ticker, for example “Apple”, “NVDA” or “7974.T” (Nintendo). Click a result to see it, or “+ Add” to put it in the list you have open. “Lists” next to the stock name lets you pick several lists at once.",
        ],
      },
      {
        title: "In NOK",
        where: "Under the list name: “In NOK”",
        body: [
          "Converts foreign prices to Norwegian kroner, the game's currency, so you can compare. The percentage change is still in the stock's own currency.",
        ],
      },
    ]],
    ["The chart", [
      {
        title: "Period and chart type",
        where: "Above the chart: 1D 5D 1M 6M 1Y 5Y Max · Line Area Candles",
        body: [
          "Choose how far back you want to look. 1D shows the day minute by minute. From 6M and longer, each candle is one day.",
          "“Candles” shows candlesticks with open, high, low and close. Learn to read them under “Read the chart”.",
          "The dotted “Period start” line shows the price where the period began. Above the line you are up for the period, below it you are down.",
        ],
      },
      {
        title: "Chart style",
        where: "Above the chart: “Chart style”",
        body: ["Change colours and look, and save your own style. The style applies to all stocks."],
      },
      {
        title: "News in the chart",
        where: "Above the chart: “News” and “From the company”",
        body: [
          "“News” shows articles from serious media. “From the company” shows the company's own releases. Each story becomes a pin in the chart, and in the panel on the right you see how the price moved afterwards.",
          "With “Sources” in the news panel you can hide media you do not want to see. Forums, Reddit and YouTube are never included.",
        ],
        tryIt: "Find a big story and see whether the price moved before or after it. Was the news already “priced in”?",
      },
      {
        title: "Patterns",
        where: "Above the chart: “Patterns”",
        body: [
          "Marks candlestick patterns, for example hammer and engulfing. The three newest are named in the chart, and below the chart you see them all, and whether they actually came true over the next five periods.",
          "You will see that patterns often do not come true. That is an important lesson in itself.",
        ],
        tryIt: "Choose 1Y and Candles, turn on Patterns, and look at the hit rate below the chart.",
      },
      {
        title: "Compare",
        where: "Above the chart: “Compare”",
        body: [
          "“Two dates” shows how much the stock rose or fell between two days you choose. “With other stocks” puts more stocks in the same chart, in percent, so you see who did best from the same starting point.",
        ],
        tryIt: "Compare Exxon (XOM) with Brent oil (BZ=F) over the last year. How closely do they follow each other?",
      },
    ]],
    ["About the stock", [
      {
        title: "Key figures with explanations",
        where: "Below the chart",
        body: [
          "Open, day high and low, volume, market cap, P/E, dividend, beta and more. Hold the mouse over a number with a dotted line under it to get a short explanation.",
        ],
      },
      {
        title: "About the company",
        where: "Below the key figures: “About the company”",
        body: [
          "What the company does, which sector it is in and how many people work there, from Yahoo Finance. Some language packs fetch the text in their own language, and you can always see the original.",
        ],
      },
      {
        title: "Alerts",
        where: "Next to the price: “Alert”",
        body: [
          "Get a message when the price goes above or below a level, or when the day's change is bigger than a number of percent. The alert comes as a system notification while the app is open. Price alerts are deleted after they fire, so you do not get the same message again.",
          "The button shows “Alert on” when the stock has an active alert.",
        ],
        tryIt: "Set an alert 5% below today's price on a stock you follow.",
      },
    ]],
    ["Heatmap and practice game", [
      {
        title: "Heatmap",
        where: "At the top: “Heatmap”",
        body: [
          "Each tile is a company. The bigger the tile, the bigger the company. Green means up today, red means down, and the colour is strongest at ±3%. Choose a list at the top. Click a tile to open the stock.",
        ],
        tryIt: "Look at “USA”. Is it the big or the small companies that are pulling the market today?",
      },
      {
        title: "Practice game",
        where: "At the top: “Practice game”, or “Buy / sell” next to the price",
        body: [
          "Before your first trade you choose the play money: dollars, euros or kroner, up to $100,000, €100,000 or NOK 1,000,000 ($10,000 unless you pick something else). Stocks in other currencies are converted at the exchange rate of the day. Brokerage is 0.05%, at least $3, €3 or NOK 29. Shares are bought in whole numbers, crypto can be bought in fractions.",
          "You trade at the exchange's real price. A market order gets the price for the minute you placed it. The app's prices are delayed by about 15 minutes for many exchanges, so the order shows “Waiting for the exchange price” until the price for that minute is ready. If you place an order while the market is closed, it gets the opening price.",
          "A limit order says “buy if the price falls to 350” or “sell if it rises to 400”. It fills the first time the price reaches the limit, at the limit price or better, and is valid for 1 day, 3 days or 1 week. You can cancel it as long as it has not filled.",
          "Under “Holdings” you see what you own, what you paid and how much each stock has moved since you bought. If you open the chart of a stock you own, a blue dotted line shows your average price, and arrows show when you bought and sold.",
          "Under “Following” you can add stocks you are considering, and see how much they have moved since you started following them. You can also press “Follow in the game” in the trade window.",
          "Every trade is signed digitally and linked to the one before, so the history cannot be changed afterwards. “The teacher says” gives you tips based on your portfolio.",
          "You get a random nickname, which you can change. “Start over” gives you a new portfolio. The old one stays in the history.",
        ],
        tryIt: "Spread your play money across five stocks in different sectors, and follow them for a month.",
      },
      {
        title: "Loans",
        where: "Practice game → “Borrow”",
        body: [
          "Like at a real broker, you can borrow against your shares: up to as much as your own money, so you can buy for twice as much. That is called leverage. Gains grow, but so do losses, because the loan stays the same size when the shares fall.",
          "Interest is 10% a year, counted per day, so paying back early costs less. The loan must be paid back within 90 days. The total value shows what you own after the loan is paid back, and the interest is taken from it day by day.",
          "If what you owe grows to more than 70% of everything you have (cash and shares), it is a margin call: the broker uses your cash and sells shares, biggest first, until it is down to 50%. The same happens if the loan is not paid back in time. Until then you cannot buy.",
          "Loans are only in the practice portfolio, not in leagues.",
        ],
        tryIt: "Borrow half of what you have, buy a stock that swings a lot, and follow how the return moves compared with without a loan.",
      },
      {
        title: "Leagues: compete with friends",
        where: "Practice game → “+ New league / join”",
        body: [
          "Create a league, choose how long it lasts and the start money, and press “Invite friends”. You get a code you send to friends, for example in a chat. They paste it under “Join a league”. Everyone in the league can invite more, so your friends can bring their friends.",
          "The one who creates the league chooses the currency and how much play money everyone gets. Everyone gets the same amount when they join, and the league table ranks by return in percent. At the top you see how many players are online. In the table, a green dot shows who has the app open now.",
          "There is no server. The apps talk directly to each other. A league order must be confirmed by another player who is online: their app signs when it saw the order arrive. That time decides the price, so nobody can backdate a trade or wait and see how the price goes.",
          "If nobody else is online, the time is confirmed by a public internet clock instead (Sectigo or DigiCert, the same ones used to timestamp software). It only gets a fingerprint of the order, not the order itself, but it sees your IP address. The order is shared with the others as soon as someone is online, and is marked “alone” in the trade log. If such an order arrives more than 15 minutes after it was made, it says “shared late”. That is normal if you have been alone for a long time, but if someone only has winners among the orders they make alone, everyone can see it.",
          "Every app checks everything it receives: that the trades are signed by the right player, that nobody has spent money they do not have, and that the price is the exchange's own price for the minute the order was confirmed. Nobody can escape a bad trade by keeping the app closed: the others work it out themselves.",
          "Under “Trade log” you see every buy and sell in the league as it happens.",
          "Each league has its own portfolio. When you press “Buy / sell”, you choose at the top whether the trade is for the practice portfolio or a league.",
          "Privacy: the others in the league see your nickname and your trades in the league. Because the apps connect directly, they can see your IP address, as in online games. The network only starts once you are in a league.",
        ],
        tryIt: "Create a 1-month league with two friends. Agree that everyone writes down why they buy. Who beats the S&P 500?",
      },
    ]],
    ["Data and privacy", [
      {
        title: "Where the data comes from",
        where: "Below the chart you see the source and the time",
        body: [
          "Prices and key figures: Yahoo Finance. Most exchanges are delayed by 15–20 minutes. Crypto is close to real time. News: Google News, filtered to serious media.",
          "The app only sends what is needed to fetch data, such as the ticker or the company name. It never sends anything about you, and it has no tracking. The exception is leagues you join yourself: then the app shares your nickname and your league trades with the others in the league.",
        ],
      },
      {
        title: "What the app is not",
        where: "",
        body: [
          "PaperTrade League is an app for learning and overview, not a broker. The prices are delayed, and nothing in the app is investment advice. To trade real stocks, use a bank or a broker.",
        ],
      },
    ]],
  ],

  patternDetail: {
    hammer: "Comes after a fall. Long lower wick, small body at the top. Buyers struck back the same day. Often only confirmed if the next candle rises.",
    shootingStar: "The opposite of the hammer. Comes after a rise. A long upper wick means buyers could not hold the high prices.",
    bullEngulfing: "The green candle opens below the previous close, but closes above the previous open. Buyers took full control that day.",
    bearEngulfing: "The red candle swallows the whole previous green one. Shows that the mood turned quickly.",
    morningStar: "A big red candle, a small “hesitant” candle, and a green candle that closes well into the first. Seen as one of the stronger turning signals.",
    eveningStar: "The mirror image of the morning star. Comes at the top of a rise.",
    doji: "Buyers and sellers ended in a draw. After a strong trend it can mean the force is running out, but it does not say which way things will go.",
  },
};
