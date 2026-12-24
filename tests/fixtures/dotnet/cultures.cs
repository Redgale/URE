using System; using System.Globalization; using System.Linq; using System.Text;
var t = new DateTime(2026, 3, 5, 14, 7, 9);
foreach (var n in new[] { "", "en-US", "de-DE", "fr-FR", "ja-JP", "ar-EG", "hi-IN", "tr-TR", "zh-Hans", "pt-BR", "sv-SE" }) {
  var c = CultureInfo.GetCultureInfo(n); Console.WriteLine($"{c.Name} | {c.EnglishName} | {c.NativeName} | {t.ToString("D", c)} | {1234567.891.ToString("N2", c)} | {0.256.ToString("P1", c)} | {c.TextInfo.ToUpper("istanbul")} | {string.Join(" ", new[] { "z", "ö", "Zebra", "apple", "Äpfel", "ı" }.OrderBy(s => s, StringComparer.Create(c, false)))}");
}
Console.WriteLine(CultureInfo.GetCultures(CultureTypes.AllCultures).Length > 700); Console.WriteLine("e\u0301".Normalize().Length + " " + "é".Normalize(NormalizationForm.FormD).Length + " " + "ﬁ".Normalize(NormalizationForm.FormKC));
Console.WriteLine(string.Compare("straße", "strasse", CultureInfo.GetCultureInfo("de-DE"), CompareOptions.IgnoreNonSpace) + " " + "résumé".IndexOf("sume", StringComparison.InvariantCulture) + " " + CultureInfo.InvariantCulture.CompareInfo.IndexOf("résumé", "sume", CompareOptions.IgnoreNonSpace));
Console.WriteLine(new IdnMapping().GetAscii("bücher.example") + " " + new IdnMapping().GetUnicode("xn--bcher-kva.example")); Console.WriteLine(CultureInfo.GetCultureInfo("zh-Hans").Name + " " + new StringInfo("👨‍👩‍👧é").LengthInTextElements);
var z = TimeZoneInfo.FindSystemTimeZoneById("Europe/Berlin"); Console.WriteLine($"{z.DisplayName} | {z.StandardName} | {z.DaylightName}"); Console.WriteLine(new RegionInfo("CH").CurrencySymbol + " " + new RegionInfo("JP").CurrencyEnglishName); Console.WriteLine(new DateTime(2026, 3, 5).ToString("D", new CultureInfo("th-TH")) + " " + CultureInfo.CurrentCulture.Name);
