// A press on a toolbar button under Liquid Glass (kn-ui press.rs, Echoes' control bar measured
// frame by frame on Logic's recordings): the capsule the button is in grows a touch at once, its
// icons with it, and a light centred on the finger eases in and follows it while it's held; let
// go, the capsule settles back and the light travels on outward as a wave and fades.
//
// Only with Settings > Glass on; without it a press looks as it always has.
import 'dart:math' as math;
import 'dart:ui';

/// A press: which capsule, where its light is centred (the finger, followed while held), when
/// it began and when it was let go (seconds).
class Press {
  Press(this.cap, this.glow, this.down);
  final int cap;
  Offset glow;
  final double down;
  double? up;
}

/// A press's look at `now` (press.rs PressLook): `grow` 1 = settled (an ease-out over ~55 ms;
/// let go, back in ~20 ms, a little under its size for ~80 ms); `light` the glow's strength,
/// fading over 200 ms once let go; `front` the release wave's radius (800 pt/s).
class PressLook {
  const PressLook(this.grow, this.light, this.front);
  final double grow, light;
  final double? front;
}

double _smoothstep(double e0, double e1, double t) {
  final x = ((t - e0) / (e1 - e0)).clamp(0.0, 1.0);
  return x * x * (3 - 2 * x);
}

PressLook pressLook(double down, double? up, double now) {
  double rise(double t) {
    final x = math.min((math.max(t, 0) + 0.005) / 0.055, 1.0);
    return 1 - (1 - x) * (1 - x);
  }

  if (up == null) {
    final g = rise(now - down);
    return PressLook(g, g, null);
  }
  // (a quick tap still shows ~150 ms)
  final end = math.max(up, down + 0.15);
  final held = rise(math.min(end, now) - down);
  final tr = math.max(now - end, 0.0);
  final under = 0.08 * math.sin(math.pi * ((tr - 0.012) / 0.09).clamp(0.0, 1.0));
  return PressLook(held * (1 - _smoothstep(0, 0.015, tr)) - under, held * (1 - _smoothstep(0, 0.2, tr)), now > end ? 800 * tr : null);
}

/// The glow's strength (0..1) `d` pt from its centre; `front`: the release wave's radius.
double glowAt(double d, double? front) {
  double f(double d) => math.exp(-math.pow(math.max(d, 0) / 34, 1.5));
  if (front == null) return f(d);
  final behind = d < front ? math.exp(-math.pow((front - d) / 60, 2)) : 1.0;
  return f(d - front) * behind;
}

/// How much the capsule grows on each side (pt) for `grow`: +1 pt each end, +0.3 pt top and
/// bottom; never under a device pixel (`px`) while it shows.
Offset pressGrow(double grow, double px) {
  if (grow < 0) return Offset(grow, 0.3 * grow);
  final floor = px >= 0.99 ? px * grow.clamp(0.0, 1.0) : 0.0;
  return Offset(math.max(grow, floor), math.max(0.3 * grow, floor));
}

/// The light's peak over a capsule `w` wide: 16 % in a narrow one, 2 % from 230 pt; none in
/// light mode (Logic shows none on its light capsules).
double lightAmp(double w, bool lightMode) => lightMode ? 0 : 0.16 + (0.02 - 0.16) * ((w - 120) / 110).clamp(0.0, 1.0);

/// The pressed capsule's light: white over the glass, strongest at `at`, inside the capsule.
void paintPressLight(Canvas c, Rect cap, Offset at, PressLook l, double amp, {double? radius}) {
  if (l.light <= 0 || amp <= 0) return;
  final r = radius ?? cap.height / 2;
  final centre = Offset(at.dx.clamp(cap.left + cap.height / 4, cap.right - cap.height / 4), cap.center.dy);
  final reach = [cap.topLeft, cap.topRight, cap.bottomLeft, cap.bottomRight].map((p) => (p - centre).distance).reduce(math.max);
  const n = 32;
  final stops = [for (var k = 0; k <= n; k++) k / n];
  final colors = [for (final t in stops) Color.fromARGB((amp * l.light * glowAt(t * reach, l.front) * 255).round().clamp(0, 255), 255, 255, 255)];
  c.save();
  c.clipRRect(RRect.fromRectAndRadius(cap.deflate(0.75), Radius.circular(math.max(r - 0.75, 0))));
  c.drawRect(cap, Paint()..shader = Gradient.radial(centre, reach, colors, stops));
  c.restore();
}
