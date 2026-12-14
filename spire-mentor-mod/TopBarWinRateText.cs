// TopBarWinRateText.cs -- the top bar's "Win 76.1% (H 74.8%)"
// (SimTopBarWinRate): the model's predicted chance of winning the run, and after
// "H" the per-floor hazard product's, their wording, colours and how long they
// stay up.
//
// Game-free on purpose (tests/unit links it); SimTopBarWinRate only lays it out.

using System;
using System.Collections.Generic;
using System.Globalization;

namespace SpireMentor;

internal enum WinRateTone
{
    Good,
    Fair,
    Warn,
    Bad,
}

/// <summary>One run of the line in one colour: a number in its tone, or (null)
/// the ivory words around the numbers.</summary>
internal readonly record struct WinRateSegment(string Text, WinRateTone? Tone);

internal static class TopBarWinRateText
{
    /// <summary>The ivory of the words around the numbers.</summary>
    public const string PrefixColor = "#E8E3D5";

    /// <summary>The most segments a line has.</summary>
    public const int MaxSegments = 5;

    /// <summary>
    /// The line after <paramref name="prefix"/> ("Win "): "Win 76.1% (H 74.8%)"
    /// with both numbers, "Win 76.1%" without the hazard one, "Win H 74.8%" with
    /// it alone, and nothing with neither.
    /// </summary>
    public static List<WinRateSegment> Segments(string prefix, double? pRun, double? pRunHazard)
    {
        var line = new List<WinRateSegment>(MaxSegments);
        double? direct = Clean(pRun), hazard = Clean(pRunHazard);
        if (direct is double p)
        {
            line.Add(new(prefix, null));
            line.Add(new(Percent(p), Tone(p)));
            if (hazard is double h)
            {
                line.Add(new(" (H ", null));
                line.Add(new(Percent(h), Tone(h)));
                line.Add(new(")", null));
            }
        }
        else if (hazard is double h)
        {
            line.Add(new(prefix + "H ", null));
            line.Add(new(Percent(h), Tone(h)));
        }
        return line;
    }

    /// <summary>A probability in [0, 1], or null for none, NaN or infinity.</summary>
    public static double? Clean(double? p) =>
        p is double v && double.IsFinite(v) ? Math.Clamp(v, 0.0, 1.0) : null;

    /// <summary>An advice's run win chance: the model's (`advice.value`), else
    /// the estimate's; null when it carries neither.</summary>
    public static double? Pick(double? modelPRun, double? estimatePRun) =>
        Clean(modelPRun) ?? Clean(estimatePRun);

    /// <summary>"76.1%".</summary>
    public static string Percent(double p) =>
        (Math.Clamp(p, 0.0, 1.0) * 100).ToString("0.0", CultureInfo.InvariantCulture) + "%";

    public static WinRateTone Tone(double p) =>
        p >= 0.65 ? WinRateTone.Good
        : p >= 0.45 ? WinRateTone.Fair
        : p >= 0.25 ? WinRateTone.Warn
        : WinRateTone.Bad;

    public static string ToneColor(WinRateTone tone) => tone switch
    {
        WinRateTone.Good => "#6CE08A",
        WinRateTone.Fair => "#D4DC68",
        WinRateTone.Warn => "#F0A848",
        _ => "#F06458",
    };
}

/// <summary>
/// The numbers on the top bar and the run they belong to. They outlive the advice
/// that carried them (the enemy's turn, animations, screens with no advice) and are
/// dropped when the run ends or another one starts.
/// </summary>
internal sealed class TopBarWinRate
{
    private ulong? _run;
    private string? _seed;

    /// <summary>The latest run win chance of this run; null until one arrives.</summary>
    public double? PRun { get; private set; }

    /// <summary>The hazard product from the same advice as <see cref="PRun"/>;
    /// null when that advice had none.</summary>
    public double? PRunHazard { get; private set; }

    /// <summary>There is something to show.</summary>
    public bool Any => PRun != null || PRunHazard != null;

    /// <summary>
    /// The run on screen now: <paramref name="run"/> identifies its node (null:
    /// no run), <paramref name="seed"/> its seed (null or empty: not readable
    /// just now, which changes nothing).
    /// </summary>
    public void Observe(ulong? run, string? seed)
    {
        string? known = string.IsNullOrEmpty(seed) ? null : seed;
        if (run == null || run != _run || (known != null && _seed != null && known != _seed))
        {
            PRun = null;
            PRunHazard = null;
            _seed = null;
        }
        _run = run;
        _seed = run == null ? null : known ?? _seed;
    }

    /// <summary>Take an advice's numbers as a pair, so the two shown are always
    /// of one position; an advice with neither keeps the last. Nothing is taken
    /// outside a run.</summary>
    public void Offer(double? pRun, double? pRunHazard = null)
    {
        double? direct = TopBarWinRateText.Clean(pRun), hazard = TopBarWinRateText.Clean(pRunHazard);
        if (_run != null && (direct != null || hazard != null))
        {
            PRun = direct;
            PRunHazard = hazard;
        }
    }
}
