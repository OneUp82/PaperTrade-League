//! Built-in stock lists. Every symbol here was checked against Yahoo when added.

pub const OSLO: &[&str] = &[
    "EQNR.OL", "DNB.OL", "KOG.OL", "TEL.OL", "AKRBP.OL", "NHY.OL", "MOWI.OL", "YAR.OL", "ORK.OL", "VAR.OL",
    "GJF.OL", "STB.OL", "SALM.OL", "AKER.OL", "SUBC.OL", "FRO.OL", "TOM.OL", "NAS.OL", "AUTO.OL", "NOD.OL",
    "KIT.OL", "SCATC.OL", "BAKKA.OL", "LSG.OL", "HAFNI.OL", "WAWI.OL", "MPCC.OL", "HAUTO.OL", "BWLPG.OL", "AKSO.OL",
    "TGS.OL", "DOFG.OL", "VEI.OL", "ENTRA.OL", "VEND.OL", "ATEA.OL", "BOUV.OL", "PROT.OL", "SB1NO.OL", "MING.OL",
    "NONG.OL", "ELK.OL", "BORR.OL", "ODL.OL", "OKEA.OL", "DNO.OL", "AUSS.OL", "HEX.OL", "EPR.OL",
    "KID.OL", "ABG.OL", "PEXIP.OL", "AKAST.OL", "NEL.OL", "AFG.OL", "BWO.OL", "GSF.OL", "NORBT.OL",
];

pub const USA: &[&str] = &[
    "^GSPC", "^IXIC", "^DJI",
    "AAPL", "MSFT", "NVDA", "GOOGL", "AMZN", "META", "AVGO", "TSLA", "BRK-B", "LLY",
    "JPM", "V", "WMT", "ORCL", "MA", "XOM", "UNH", "COST", "NFLX", "JNJ",
    "PG", "HD", "ABBV", "BAC", "CRM", "KO", "PLTR", "CVX", "AMD", "MRK",
    "CSCO", "TMUS", "WFC", "PEP", "IBM", "ABT", "LIN", "MCD", "GE", "ACN",
    "NOW", "ISRG", "DIS", "INTU", "MS", "AXP", "TMO", "GS", "AMGN", "QCOM",
    "VZ", "TXN", "CAT", "RTX", "BKNG", "SPGI", "PM", "ADBE", "PFE", "UBER",
    "BLK", "T", "NEE", "LOW", "HON", "SCHW", "C", "PGR", "UNP", "BSX",
    "SYK", "ETN", "TJX", "AMAT", "DE", "ANET", "COP", "MU", "LRCX", "BA",
    "ADP", "KLAC", "MDT", "PANW", "GILD", "CB", "VRTX", "MRSH", "ADI", "SBUX",
    "CRWD", "MO", "PLD", "CMCSA", "LMT", "SO", "ICE", "INTC", "CRWV", "ANT", "SPCX",
];

pub const ASIA: &[&str] = &[
    // Japan
    "7203.T", "6758.T", "7974.T", "6861.T", "8306.T", "9984.T", "6501.T", "8035.T", "9983.T", "4063.T",
    "7267.T", "6902.T", "7731.T", "7751.T", "6752.T", "4502.T", "9432.T", "9433.T", "6098.T", "6981.T",
    "8058.T", "8001.T", "6367.T", "7741.T", "6594.T", "7011.T", "6723.T", "6857.T", "9766.T", "9697.T", "7832.T",
    // Korea
    "005930.KS", "000660.KS", "066570.KS", "373220.KS", "051910.KS", "003550.KS", "005380.KS", "000270.KS",
    "035420.KS", "035720.KS", "207940.KS", "006400.KS", "005490.KS", "068270.KS", "012330.KS", "105560.KS",
    // Hongkong and China
    "0700.HK", "9988.HK", "3690.HK", "1810.HK", "1211.HK", "9618.HK", "1070.HK", "000100.SZ", "0992.HK",
    "2318.HK", "0941.HK", "1299.HK", "9999.HK", "9888.HK",
    // Taiwan
    "2330.TW", "2317.TW", "2454.TW", "2357.TW",
];

/// Large, established coins only. No stablecoins, no meme coins.
pub const CRYPTO: &[&str] = &[
    "BTC-USD", "ETH-USD", "XMR-USD", "SOL-USD", "XRP-USD", "BNB-USD", "ADA-USD", "LTC-USD",
    "TRX-USD", "LINK-USD", "DOT-USD", "AVAX-USD", "BCH-USD", "XLM-USD", "ATOM-USD",
];

pub const EUROPE: &[&str] = &[
    "ASML.AS", "SAP.DE", "NOVO-B.CO", "NESN.SW", "MC.PA", "SIE.DE", "AZN.L", "SHEL.L", "RO.SW", "NOVN.SW",
    "TTE.PA", "OR.PA", "ALV.DE", "HSBA.L", "ULVR.L", "SAN.PA", "RMS.PA", "SU.PA", "AIR.PA", "DTE.DE",
    "IBE.MC", "ITX.MC", "ENEL.MI", "RACE.MI", "UBSG.SW", "BNP.PA", "ADYEN.AS", "PRX.AS", "INGA.AS", "RHM.DE",
    "BA.L", "GSK.L", "RIO.L", "BP.L", "DGE.L", "LSEG.L", "VOLV-B.ST", "ATCO-A.ST", "ERIC-B.ST", "INVE-B.ST",
    "SAAB-B.ST", "NDA-SE.ST", "DSV.CO", "VWS.CO", "ORSTED.CO", "NOKIA.HE", "BMW.DE", "VOW3.DE", "MBG.DE", "ENR.DE",
];

pub const INDICES: &[&str] = &[
    "OSEBX.OL", "^GSPC", "^IXIC", "^DJI", "^RUT", "^VIX", "^STOXX50E", "^GDAXI", "^FTSE", "^FCHI",
    "^OMX", "^N225", "^KS11", "^HSI", "000001.SS", "^TWII", "^SOX",
];

pub const TECH: &[&str] = &[
    "AAPL", "MSFT", "NVDA", "GOOGL", "META", "AMZN", "NFLX", "ORCL", "CRM", "ADBE",
    "NOW", "INTU", "IBM", "CSCO", "SHOP", "SPOT", "UBER", "ABNB", "PLTR", "SNOW",
    "CRWD", "PANW", "NET", "DDOG", "TEAM", "SAP.DE", "ASML.AS", "PRX.AS", "ADYEN.AS", "ERIC-B.ST",
    "NOKIA.HE", "005930.KS", "6758.T", "9984.T", "0700.HK", "9988.HK", "3690.HK", "1810.HK", "NOD.OL", "KIT.OL",
    "ATEA.OL", "BOUV.OL", "PEXIP.OL",
];

pub const SEMIS: &[&str] = &[
    "NVDA", "AMD", "AVGO", "TSM", "ASML", "INTC", "MU", "QCOM", "TXN", "ARM",
    "AMAT", "LRCX", "KLAC", "ADI", "MRVL", "NXPI", "ON", "SMCI", "ANET", "CRWV",
    "000660.KS", "005930.KS", "2330.TW", "8035.T", "6857.T", "IFX.DE", "STMPA.PA", "NOD.OL", "^SOX",
];

pub const OIL_GAS: &[&str] = &[
    "EQNR.OL", "AKRBP.OL", "VAR.OL", "OKEA.OL", "DNO.OL", "AKSO.OL", "SUBC.OL", "TGS.OL", "BORR.OL", "ODL.OL",
    "DOFG.OL", "XOM", "CVX", "COP", "OXY", "EOG", "SLB", "HAL", "PBR", "SHEL.L", "BP.L", "TTE.PA", "ENI.MI",
];

pub const RENEWABLE: &[&str] = &[
    "SCATC.OL", "NEL.OL", "VWS.CO", "ORSTED.CO", "NEE", "FSLR", "ENPH", "SEDG", "PLUG",
    "BE", "IBE.MC", "ENR.DE", "RUN",
];

pub const SHIPPING: &[&str] = &[
    "FRO.OL", "HAFNI.OL", "WAWI.OL", "HAUTO.OL", "MPCC.OL", "BWLPG.OL", "SNI.OL", "ODF.OL", "KCC.OL",
    "FLNG", "2020.OL", "CMBT", "MAERSK-B.CO", "HLAG.DE", "ZIM", "DHT", "STNG",
];

pub const SEAFOOD: &[&str] = &["MOWI.OL", "SALM.OL", "LSG.OL", "BAKKA.OL", "GSF.OL", "AUSS.OL", "ANDF.OL"];

pub const FINANCE: &[&str] = &[
    "DNB.OL", "STB.OL", "GJF.OL", "SB1NO.OL", "MING.OL", "NONG.OL", "SPOL.OL", "PROT.OL", "ABG.OL", "JPM",
    "BAC", "WFC", "GS", "MS", "V", "MA", "AXP", "BLK", "SCHW", "BRK-B", "HSBA.L", "UBSG.SW", "BNP.PA",
    "NDA-SE.ST", "ALV.DE",
];

pub const DEFENCE: &[&str] = &[
    "KOG.OL", "LMT", "RTX", "NOC", "GD", "BA", "KTOS", "AVAV", "RHM.DE", "HAG.DE", "BA.L", "SAAB-B.ST",
    "HO.PA", "LDO.MI", "012450.KS", "7011.T",
];

pub const HEALTH: &[&str] = &[
    "NOVO-B.CO", "LLY", "JNJ", "PFE", "MRK", "ABBV", "AMGN", "GILD", "VRTX", "REGN", "ISRG", "TMO",
    "UNH", "AZN.L", "GSK.L", "RO.SW", "NOVN.SW", "SAN.PA", "4502.T", "207940.KS", "PHO.OL", "MEDI.OL",
];

pub const GAMING: &[&str] = &[
    "7974.T", "6758.T", "9697.T", "9684.T", "9766.T", "7832.T", "3659.T", "0700.HK", "NTES",
    "TTWO", "RBLX", "U", "DIS", "NFLX", "SPOT", "EMBRAC-B.ST", "UBI.PA", "CDR.WA", "036570.KS",
    "251270.KS", "259960.KS",
];

pub const CARS: &[&str] = &[
    "TSLA", "7203.T", "7267.T", "1211.HK", "005380.KS", "000270.KS", "VOW3.DE", "BMW.DE", "MBG.DE", "STLAM.MI",
    "RACE.MI", "F", "GM", "RIVN", "LCID", "NIO", "XPEV", "LI", "VOLCAR-B.ST", "373220.KS",
];

pub const COMMODITIES: &[&str] = &[
    "BZ=F", "CL=F", "NG=F", "GC=F", "SI=F", "HG=F", "PL=F", "ALI=F", "ZW=F", "KC=F", "CC=F",
];

pub const FX: &[&str] = &[
    "USDNOK=X", "EURNOK=X", "GBPNOK=X", "SEKNOK=X", "DKKNOK=X", "JPYNOK=X", "EURUSD=X", "DX-Y.NYB",
];

pub fn market(name: &str) -> Option<&'static [&'static str]> {
    match name {
        "oslo" => Some(OSLO),
        "usa" => Some(USA),
        "asia" => Some(ASIA),
        "europe" => Some(EUROPE),
        "crypto" => Some(CRYPTO),
        _ => None,
    }
}
