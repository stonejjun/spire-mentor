// SimTopBarWinRate.cs -- "Win 76.1% (H 74.8%)" on the game's top bar, left of
// the map button: the model's predicted chance of winning the run, and its
// hazard estimate when the advisor sends one (TopBarWinRateText).
//
// Drawn on the mod's own CanvasLayer over NTopBar's widgets, never inside the
// game's scene tree, so it cannot collide with another top-bar mod. A 150 ms
// Godot.Timer follows the bar (no _Process: the mod has no source generators).
// Every node ignores the mouse. Unlike the advice panel it is not cleared with
// the advice, so it stays up through the enemy's turn and in the Coach style
// (it names no move). Main thread only.

using System;
using System.Collections.Generic;
using Godot;
using MegaCrit.Sts2.Core.AutoSlay.Helpers;
using MegaCrit.Sts2.Core.Helpers;
using MegaCrit.Sts2.Core.Nodes;
using MegaCrit.Sts2.Core.Nodes.CommonUi;
using MegaCrit.Sts2.Core.Runs;

namespace SpireMentor;

internal sealed class SimTopBarWinRate
{
    public static readonly SimTopBarWinRate Instance = new();

    private const float GapToWidget = 14f;
    private const int FontSize = 24;

    private readonly TopBarWinRate _rate = new();
    private CanvasLayer? _layer;
    private HBoxContainer? _box;
    private readonly Label[] _parts = new Label[TopBarWinRateText.MaxSegments];
    private ulong _fontFromBar;

    private SimTopBarWinRate()
    {
    }

    /// <summary>Take the run win chances of a fresh advice, if it has any.
    /// Never throws.</summary>
    public void OnAdvice(SimAdvice advice)
    {
        try
        {
            double? pRun = TopBarWinRateText.Pick(advice.Value?.PRun, advice.Estimate?.PRun);
            double? hazard = TopBarWinRateText.Clean(advice.Value?.PRunHazard);
            if (pRun == null && hazard == null)
            {
                return;
            }
            ObserveRun();
            _rate.Offer(pRun, hazard);
            if (_rate.Any && EnsureLayer())
            {
                Refresh();
            }
        }
        catch (Exception ex)
        {
            Logger.Log($"[SimTopBarWinRate] Advice ignored: {ex.Message}");
        }
    }

    /// <summary>Tell the number which run is on screen; true in a run.</summary>
    private bool ObserveRun()
    {
        NRun? run = NRun.Instance;
        if (run == null || !GodotObject.IsInstanceValid(run))
        {
            _rate.Observe(null, null);
            return false;
        }
        _rate.Observe(run.GetInstanceId(), RunManager.Instance.DebugOnlyGetState()?.Rng.StringSeed);
        return true;
    }

    private bool EnsureLayer()
    {
        if (_layer != null && GodotObject.IsInstanceValid(_layer))
        {
            return true;
        }
        if (Engine.GetMainLoop() is not SceneTree tree)
        {
            return false;
        }
        // The SpireMentor*Layer name puts it under Ctrl+H (SimUiHide).
        var layer = new CanvasLayer { Name = "SpireMentorTopBarWinRateLayer", Layer = 98 };
        var box = new HBoxContainer
        {
            Name = "SpireMentorTopBarWinRate",
            MouseFilter = Control.MouseFilterEnum.Ignore,
            FocusMode = Control.FocusModeEnum.None,
            Visible = false,
        };
        box.AddThemeConstantOverride("separation", 0);
        for (int i = 0; i < _parts.Length; i++)
        {
            _parts[i] = OutlinedLabel();
            box.AddChild(_parts[i]);
        }
        layer.AddChild(box);

        var ticker = new Godot.Timer
        {
            Name = "SpireMentorTopBarWinRateTicker",
            WaitTime = 0.15,
            Autostart = true,
            OneShot = false,
        };
        ticker.Connect(Godot.Timer.SignalName.Timeout, Callable.From(OnTick));
        layer.AddChild(ticker);

        tree.Root.AddChildSafely(layer);
        _layer = layer;
        _box = box;
        _fontFromBar = 0;
        return true;
    }

    private static Label OutlinedLabel()
    {
        var label = new Label
        {
            MouseFilter = Control.MouseFilterEnum.Ignore,
            FocusMode = Control.FocusModeEnum.None,
            VerticalAlignment = VerticalAlignment.Center,
        };
        label.AddThemeFontSizeOverride("font_size", FontSize);
        label.AddThemeColorOverride("font_outline_color", Color.FromHtml("#000000CC"));
        label.AddThemeConstantOverride("outline_size", 4);
        label.AddThemeColorOverride("font_shadow_color", Color.FromHtml("#00000080"));
        label.AddThemeConstantOverride("shadow_offset_x", 2);
        label.AddThemeConstantOverride("shadow_offset_y", 3);
        label.AddThemeConstantOverride("shadow_outline_size", 4);
        return label;
    }

    private void OnTick()
    {
        try
        {
            Refresh();
        }
        catch (Exception ex)
        {
            Logger.Log($"[SimTopBarWinRate] Refresh failed: {ex.Message}");
        }
    }

    private void Refresh()
    {
        if (_box == null || !GodotObject.IsInstanceValid(_box) || !_box.IsInsideTree())
        {
            return;
        }
        NTopBar? bar = ObserveRun() ? SimTopBarLayout.TopBar() : null;
        bool shown = SpireMentorModConfig.ShowHud && SimConfig.Instance.Overlay &&
                     SimRuntime.Mode != SimMode.Off && !SimUiHide.Hidden;
        if (!shown || !_rate.Any || bar == null || !bar.IsVisibleInTree())
        {
            _box.Visible = false;
            return;
        }

        // Left of the leftmost of the map button and the run timer (the timer
        // shows with the map or a menu open); a run with no map button
        // (Blitz) measures from the deck and settings buttons.
        Control? anchor = Leftmost(bar.Map, bar.Timer) ?? Leftmost(bar.Deck, bar.Pause);
        if (anchor == null)
        {
            _box.Visible = false;
            return;
        }

        BorrowFont(bar);
        Write(TopBarWinRateText.Segments(L10n.T("Win "), _rate.PRun, _rate.PRunHazard));

        _box.Visible = true;
        _box.ResetSize();
        Vector2 size = _box.Size;
        Rect2 left = anchor.GetGlobalRect();
        Rect2 row = OnScreen(bar.Map) ? bar.Map.GetGlobalRect() : left;
        var want = new Vector2(
            Math.Max(0f, left.Position.X - size.X - GapToWidget),
            row.Position.Y + (row.Size.Y - size.Y) * 0.5f);
        if (_box.Position.DistanceTo(want) > 0.5f)
        {
            _box.Position = want;
        }
    }

    private void Write(List<WinRateSegment> line)
    {
        for (int i = 0; i < _parts.Length; i++)
        {
            Label part = _parts[i];
            part.Visible = i < line.Count;
            if (i >= line.Count)
            {
                continue;
            }
            (string text, WinRateTone? tone) = line[i];
            if (part.Text != text)
            {
                part.Text = text;
            }
            Color color = Color.FromHtml(tone is { } t
                ? TopBarWinRateText.ToneColor(t)
                : TopBarWinRateText.PrefixColor);
            if (part.GetThemeColor("font_color") != color)
            {
                part.AddThemeColorOverride("font_color", color);
            }
        }
    }

    private static bool OnScreen(Control? widget) =>
        widget != null && GodotObject.IsInstanceValid(widget) && widget.IsVisibleInTree();

    private static Control? Leftmost(Control? a, Control? b)
    {
        if (!OnScreen(a))
        {
            return OnScreen(b) ? b : null;
        }
        return OnScreen(b) && b!.GetGlobalRect().Position.X < a!.GetGlobalRect().Position.X ? b : a;
    }

    /// <summary>Write in the font of the top bar's own numbers (which carries
    /// the game's per-language substitute). Looked up once per bar.</summary>
    private void BorrowFont(NTopBar bar)
    {
        ulong id = bar.GetInstanceId();
        if (id == _fontFromBar || bar.Gold == null || !GodotObject.IsInstanceValid(bar.Gold))
        {
            return;
        }
        _fontFromBar = id;
        Label? source = UiHelper.FindFirst<Label>(bar.Gold);
        if (source == null)
        {
            return;
        }
        Font font = source.GetThemeFont("font");
        foreach (Label part in _parts)
        {
            part.AddThemeFontOverride("font", font);
        }
    }
}
