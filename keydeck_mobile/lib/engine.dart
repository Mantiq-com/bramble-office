// Keydeck's document library (Rust: keynote-linux/crates/kn-app/src/ffi.rs, libkn_app.so): the
// desktop's presentations, editing logic and slide drawing, with no interface of its own.
// Everything on screen is Flutter's; this tells the engine what happened (a tap or a drag at a
// slide point, text typed, a command) and asks it for state as data and for the slides' pixels.
import 'dart:async';
import 'dart:convert';
import 'dart:ffi';
import 'dart:io' show Platform, stderr;
import 'dart:isolate';
import 'dart:ui' as ui;

import 'package:ffi/ffi.dart';
import 'package:flutter/services.dart';

typedef _S = Pointer<Utf8> Function();
typedef _VS = Void Function(Pointer<Utf8>);
typedef _DS = void Function(Pointer<Utf8>);

/// The Content Hub's catalogue, searches, thumbnails and downloads (ffi.rs kd_hub): they
/// hold no document, so the slow ones run on a worker isolate with its own handle.
dynamic hubSync(String kind, String arg) {
  final lib = DynamicLibrary.open('libkn_app.so');
  final f = lib.lookupFunction<Pointer<Utf8> Function(Pointer<Utf8>, Pointer<Utf8>), Pointer<Utf8> Function(Pointer<Utf8>, Pointer<Utf8>)>('kd_hub');
  final free = lib.lookupFunction<Void Function(Pointer<Utf8>), void Function(Pointer<Utf8>)>('kd_free_str');
  final k = kind.toNativeUtf8(), a = arg.toNativeUtf8();
  try {
    final r = f(k, a);
    if (r == nullptr) return null;
    final s = r.toDartString();
    free(r);
    return jsonDecode(s);
  } finally {
    malloc.free(k);
    malloc.free(a);
  }
}

Future<dynamic> hubAsync(String kind, String arg) => Isolate.run(() => hubSync(kind, arg));

/// The app's synced folder (Settings > Sync; ffi.rs kd_sync over kn_sync::app_call): its
/// account, Test Connection and a sync, `method` with `args` as JSON. It holds no document, so
/// the slow ones run on a worker isolate with its own handle.
dynamic syncCall(String method, Map<String, Object?> args) {
  final lib = DynamicLibrary.open('libkn_app.so');
  final f = lib.lookupFunction<Pointer<Utf8> Function(Pointer<Utf8>, Pointer<Utf8>), Pointer<Utf8> Function(Pointer<Utf8>, Pointer<Utf8>)>('kd_sync');
  final free = lib.lookupFunction<Void Function(Pointer<Utf8>), void Function(Pointer<Utf8>)>('kd_free_str');
  final m = method.toNativeUtf8(), a = jsonEncode(args).toNativeUtf8();
  try {
    final r = f(m, a);
    if (r == nullptr) return null;
    final s = r.toDartString();
    free(r);
    return jsonDecode(s);
  } finally {
    malloc.free(m);
    malloc.free(a);
  }
}

Future<dynamic> syncAsync(String method, Map<String, Object?> args) => Isolate.run(() => syncCall(method, args));

/// Pixels drawn on a worker isolate of its own, so the UI thread never waits for them: a
/// slide's dynamic background (ffi.rs kd_motion_draw: just the background kd_motion_handle
/// copied out) or a drawing the engine set up (kd_render_job_draw: the scene and pictures).
class _DrawWorker {
  SendPort? _to;
  Future<void>? _starting;
  final _replies = <int, Completer<TransferableTypedData?>>{};
  int _next = 0;

  Future<void> _start() async {
    final from = ReceivePort();
    final ready = Completer<void>();
    from.listen((m) {
      if (m is SendPort) {
        _to = m;
        ready.complete();
      } else if (m is List) {
        _replies.remove(m[0] as int)?.complete(m[1] as TransferableTypedData?);
      }
    });
    await Isolate.spawn(_main, from.sendPort);
    await ready.future;
  }

  /// `kind` 0: a background (`arg` its handle) at `t` seconds; 1: a drawing (`arg` the job).
  Future<Uint8List?> draw(int kind, int arg, double t, int w, int h) async {
    await (_starting ??= _start());
    final id = _next++;
    final c = _replies[id] = Completer<TransferableTypedData?>();
    _to!.send([id, kind, arg, t, w, h]);
    return (await c.future)?.materialize().asUint8List();
  }

  static void _main(SendPort back) {
    final lib = DynamicLibrary.open('libkn_app.so');
    final motion = lib.lookupFunction<Int32 Function(IntPtr, Float, Pointer<Uint8>, Uint32, Uint32), int Function(int, double, Pointer<Uint8>, int, int)>('kd_motion_draw');
    final job = lib.lookupFunction<Int32 Function(IntPtr, Pointer<Uint8>, Uint32, Uint32), int Function(int, Pointer<Uint8>, int, int)>('kd_render_job_draw');
    final port = ReceivePort();
    back.send(port.sendPort);
    port.listen((m) {
      final l = m as List;
      final w = l[4] as int, h = l[5] as int;
      final buf = malloc<Uint8>(w * h * 4);
      try {
        final rc = l[1] == 0 ? motion(l[2] as int, l[3] as double, buf, w, h) : job(l[2] as int, buf, w, h);
        back.send([l[0], rc == 0 ? TransferableTypedData.fromList([buf.asTypedList(w * h * 4)]) : null]);
      } finally {
        malloc.free(buf);
      }
    });
  }
}

/// Backgrounds play on one worker, slides and thumbnails are drawn on another (a slow photo
/// never holds up the background).
final _motionWorker = _DrawWorker(), _slideWorker = _DrawWorker();

class Engine {
  Engine() : _lib = DynamicLibrary.open('libkn_app.so');
  final DynamicLibrary _lib;

  late final _home = _lib.lookupFunction<_VS, _DS>('kd_home');
  late final _init = _lib.lookupFunction<Void Function(), void Function()>('kd_init');
  late final _free = _lib.lookupFunction<Void Function(Pointer<Utf8>), void Function(Pointer<Utf8>)>('kd_free_str');
  late final _error = _lib.lookupFunction<_S, Pointer<Utf8> Function()>('kd_error');
  late final _open = _lib.lookupFunction<Int32 Function(Pointer<Utf8>), int Function(Pointer<Utf8>)>('kd_open');
  late final _openStart = _lib.lookupFunction<_VS, _DS>('kd_open_start');
  late final _openPoll = _lib.lookupFunction<_S, Pointer<Utf8> Function()>('kd_open_poll');
  late final _openCancel = _lib.lookupFunction<Void Function(), void Function()>('kd_open_cancel');
  late final _new = _lib.lookupFunction<Int32 Function(Uint32), int Function(int)>('kd_new');
  late final _themes = _lib.lookupFunction<_S, Pointer<Utf8> Function()>('kd_themes');
  late final _save = _lib.lookupFunction<Int32 Function(Pointer<Utf8>), int Function(Pointer<Utf8>)>('kd_save');
  late final _export = _lib.lookupFunction<Int32 Function(Pointer<Utf8>), int Function(Pointer<Utf8>)>('kd_export');
  late final _geometry = _lib.lookupFunction<_S, Pointer<Utf8> Function()>('kd_geometry');
  late final _navigator = _lib.lookupFunction<_S, Pointer<Utf8> Function()>('kd_navigator');
  late final _hit = _lib.lookupFunction<Pointer<Utf8> Function(Float, Float, Float), Pointer<Utf8> Function(double, double, double)>('kd_hit');
  late final _tap = _lib.lookupFunction<Void Function(Float, Float, Float, Uint32, Bool), void Function(double, double, double, int, bool)>('kd_tap');
  late final _hold = _lib.lookupFunction<Void Function(Float, Float, Float), void Function(double, double, double)>('kd_hold');
  late final _drag = _lib.lookupFunction<Void Function(Uint32, Float, Float, Float, Bool, Bool), void Function(int, double, double, double, bool, bool)>('kd_drag');
  late final _textPoint = _lib.lookupFunction<Void Function(Float, Float, Uint32), void Function(double, double, int)>('kd_text_point');
  late final _overlays = _lib.lookupFunction<_S, Pointer<Utf8> Function()>('kd_overlays');
  late final _contextMenu = _lib.lookupFunction<Pointer<Utf8> Function(Int32), Pointer<Utf8> Function(int)>('kd_context_menu');
  late final _popover = _lib.lookupFunction<Pointer<Utf8> Function(Pointer<Utf8>), Pointer<Utf8> Function(Pointer<Utf8>)>('kd_popover');
  late final _action = _lib.lookupFunction<_VS, _DS>('kd_action');
  late final _text = _lib.lookupFunction<_VS, _DS>('kd_text');
  late final _key = _lib.lookupFunction<Void Function(Pointer<Utf8>, Bool, Bool, Bool), void Function(Pointer<Utf8>, bool, bool, bool)>('kd_key');
  late final _paste = _lib.lookupFunction<_VS, _DS>('kd_paste');
  late final _pasteHtml = _lib.lookupFunction<Void Function(Pointer<Utf8>, Pointer<Utf8>), void Function(Pointer<Utf8>, Pointer<Utf8>)>('kd_paste_html');
  late final _copied = _lib.lookupFunction<_S, Pointer<Utf8> Function()>('kd_copied');
  late final _menus = _lib.lookupFunction<_S, Pointer<Utf8> Function()>('kd_menus');
  late final _run = _lib.lookupFunction<_VS, _DS>('kd_run');
  late final _toolbar = _lib.lookupFunction<_VS, _DS>('kd_toolbar');
  late final _status = _lib.lookupFunction<_S, Pointer<Utf8> Function()>('kd_status');
  late final _chrome = _lib.lookupFunction<_S, Pointer<Utf8> Function()>('kd_chrome');
  late final _inspector = _lib.lookupFunction<_S, Pointer<Utf8> Function()>('kd_inspector');
  late final _inspectorSet = _lib.lookupFunction<Void Function(Pointer<Utf8>, Pointer<Utf8>), void Function(Pointer<Utf8>, Pointer<Utf8>)>('kd_inspector_set');
  late final _thumbnail = _lib.lookupFunction<Pointer<Uint8> Function(Uint64, Uint32, Pointer<Uint32>), Pointer<Uint8> Function(int, int, Pointer<Uint32>)>('kd_thumbnail');
  late final _freeBytes = _lib.lookupFunction<Void Function(Pointer<Uint8>, Uint32), void Function(Pointer<Uint8>, int)>('kd_free_bytes');
  late final _show = _lib.lookupFunction<_S, Pointer<Utf8> Function()>('kd_show');
  late final _showGo = _lib.lookupFunction<_VS, _DS>('kd_show_go');
  late final _renderJob = _lib.lookupFunction<IntPtr Function(Uint32, Float, Float, Float, Uint32), int Function(int, double, double, double, int)>('kd_render_job');
  late final _layoutJob = _lib.lookupFunction<IntPtr Function(Uint32, Uint32), int Function(int, int)>('kd_layout_job');
  late final _motionHandle = _lib.lookupFunction<IntPtr Function(Uint32), int Function(int)>('kd_motion_handle');
  late final _motionFree = _lib.lookupFunction<Void Function(IntPtr), void Function(int)>('kd_motion_free');
  late final _motion = _lib.lookupFunction<Int32 Function(Uint32, Float, Pointer<Uint8>, Uint32, Uint32), int Function(int, double, Pointer<Uint8>, int, int)>('kd_motion');
  late final _tick = _lib.lookupFunction<Int32 Function(), int Function()>('kd_tick');
  late final _motionPreset = _lib.lookupFunction<Int32 Function(Uint32, Pointer<Uint8>, Uint32, Uint32), int Function(int, Pointer<Uint8>, int, int)>('kd_motion_preset');
  late final _notes = _lib.lookupFunction<_S, Pointer<Utf8> Function()>('kd_notes');
  late final _outline = _lib.lookupFunction<_S, Pointer<Utf8> Function()>('kd_outline');
  late final _urls = _lib.lookupFunction<_S, Pointer<Utf8> Function()>('kd_urls');
  late final _playStart = _lib.lookupFunction<Void Function(Uint32, Bool), void Function(int, bool)>('kd_play_start');
  late final _playFrame = _lib.lookupFunction<Pointer<Uint8> Function(Float, Float, Float, Pointer<Utf8>, Pointer<Uint32>), Pointer<Uint8> Function(double, double, double, Pointer<Utf8>, Pointer<Uint32>)>('kd_play_frame');
  late final _playStatus = _lib.lookupFunction<_S, Pointer<Utf8> Function()>('kd_play_status');
  late final _playStop = _lib.lookupFunction<Void Function(), void Function()>('kd_play_stop');
  late final _showFrame = _lib.lookupFunction<Int32 Function(Uint32, Uint32, Pointer<Uint8>, Uint32, Uint32), int Function(int, int, Pointer<Uint8>, int, int)>('kd_show_frame');

  String _take(Pointer<Utf8> p) {
    if (p == nullptr) return '';
    final s = p.toDartString();
    _free(p);
    return s;
  }

  T _str<T>(String s, T Function(Pointer<Utf8>) f) {
    final p = s.toNativeUtf8();
    try {
      return f(p);
    } finally {
      calloc.free(p);
    }
  }

  dynamic _json(Pointer<Utf8> p) {
    final s = _take(p);
    return s.isEmpty ? null : jsonDecode(s);
  }

  Map<String, dynamic> _map(Pointer<Utf8> p) => (_json(p) as Map<String, dynamic>?) ?? {};

  void start(String home) {
    _str(home, _home);
    _init();
  }

  /// KEYDECK_SLOW=<ms> (the performance checks): engine calls over that (4 ms) on the UI thread, to stderr.
  static final _slow = Platform.environment['KEYDECK_SLOW'] != null;
  static final _slowUs = ((double.tryParse(Platform.environment['KEYDECK_SLOW'] ?? '') ?? 4) * 1000).round();
  T _timed<T>(String name, T Function() f) {
    if (!_slow) return f();
    final sw = Stopwatch()..start();
    final r = f();
    if (sw.elapsedMicroseconds > _slowUs) stderr.writeln('slow ${sw.elapsedMicroseconds / 1000} ms: $name');
    return r;
  }

  /// Pixels the engine drew into a buffer of `w` × `h`, as an image (null when it couldn't).
  Future<ui.Image?> _image(int w, int h, int Function(Pointer<Uint8> buf) draw) async {
    if (w <= 0 || h <= 0) return null;
    final n = w * h * 4;
    final buf = malloc<Uint8>(n);
    ui.ImmutableBuffer buffer;
    try {
      if (_timed('draw ${w}x$h', () => draw(buf)) != 0) return null;
      // (the engine's copy of the pixels, made before the buffer goes)
      buffer = await ui.ImmutableBuffer.fromUint8List(buf.asTypedList(n));
    } finally {
      malloc.free(buf);
    }
    return _decode(buffer, w, h);
  }

  Future<ui.Image> _decode(ui.ImmutableBuffer buffer, int w, int h) async {
    final desc = ui.ImageDescriptor.raw(buffer, width: w, height: h, pixelFormat: ui.PixelFormat.rgba8888);
    final codec = await desc.instantiateCodec();
    final img = (await codec.getNextFrame()).image;
    codec.dispose();
    desc.dispose();
    buffer.dispose();
    return img;
  }

  // ---- files ----
  String get error => _take(_error());
  String? open(String path) => _str(path, _open) == 0 ? null : error;

  /// Opens a presentation on a thread of the engine's own ([openPoll] says how it's going).
  void openStart(String path) => _str(path, _openStart);

  /// null: nothing being opened; {state: opening, name, preview} | {state: opened} |
  /// {state: failed, message} | {state: cancelled}.
  Map<String, dynamic>? openPoll() => _json(_openPoll()) as Map<String, dynamic>?;
  void openCancel() => _openCancel();
  String? create(int theme) => _new(theme) == 0 ? null : error;
  String? save(String path) => _str(path, _save) == 0 ? null : error;
  String? export(String path) => _str(path, _export) == 0 ? null : error;

  /// The theme chooser: {themes: [{name, preview}], recent: [{path, name}], default}.
  Map<String, dynamic> themes() => _map(_themes());

  // ---- the slides ----

  /// {size: [w, h], count, current, selected, key}.
  Map<String, dynamic> geometry() => _timed('geometry', () => _map(_geometry()));

  /// {slides: [{key, skipped, depth, collapsed, hidden, number, index}], current, selected}.
  Map<String, dynamic> navigator() => _timed('navigator', () => _map(_navigator()));

  /// Part of slide `index`: slide points from (`x`, `y`) at `scale` pixels a point, `w` × `h`
  /// pixels. `mode` 0 all, 1 without what's being dragged, 2 only that.
  /// (Drawn on the slides' worker isolate: the scene is taken now, the pixels come later.)
  Future<ui.Image?> render(int index, double scale, double x, double y, int w, int h, {int mode = 0}) => _job(_timed('job', () => _renderJob(index, scale, x, y, mode)), w, h);

  Future<ui.Image?> _job(int job, int w, int h) async {
    if (job == 0 || w <= 0 || h <= 0) return null;
    final px = await _slideWorker.draw(1, job, 0, w, h);
    if (px == null) return null;
    return _decode(await ui.ImmutableBuffer.fromUint8List(px), w, h);
  }

  /// A layout's picture (the Add Slide popover's `index`), `w` × `h` pixels.
  /// Slide `index`'s dynamic background at `t` seconds, `w` × `h` pixels (null: it has none).
  Future<ui.Image?> motion(int index, double t, int w, int h) => _image(w, h, (b) => _motion(index, t, b, w, h));

  /// Slide `index`'s dynamic background for [motionOff] (0: it has none); [motionFree] it after.
  int motionHandle(int index) => _motionHandle(index);
  void motionFree(int handle) => _motionFree(handle);

  /// A [motionHandle]'s background at `t` seconds, drawn on the worker isolate.
  Future<ui.Image?> motionOff(int handle, double t, int w, int h) async {
    if (handle == 0 || w <= 0 || h <= 0) return null;
    final px = await _motionWorker.draw(0, handle, t, w, h);
    if (px == null) return null;
    return _decode(await ui.ImmutableBuffer.fromUint8List(px), w, h);
  }

  /// The theme's dynamic background preset `index`, `w` × `h` pixels.
  Future<ui.Image?> motionPreset(int index, int w, int h) => _image(w, h, (b) => _motionPreset(index, b, w, h));

  Future<ui.Image?> renderLayout(int index, int w, int h) => _job(_layoutJob(index, w), w, h);

  /// What's under a slide point: {what: handle|lineEnd|editing|selected|object|none, id, handle}.
  Map<String, dynamic> hit(double x, double y, double tol) => _map(_hit(x, y, tol));
  void tap(double x, double y, double tol, {int count = 1, bool shift = false}) => _tap(x, y, tol, count, shift);
  void hold(double x, double y, double tol) => _hold(x, y, tol);

  /// A drag on the slide: kind 1 starts, 0 moves, 2 ends, 3 cancels.
  void drag(int kind, double x, double y, double tol, {bool shift = false, bool ctrl = false}) => _timed('drag', () => _drag(kind, x, y, tol, shift, ctrl));

  /// The caret (end 0) or the text selection's moving end (1) / other end (2) to a slide point.
  void textPoint(double x, double y, int end) => _textPoint(x, y, end);

  /// {selection: [{id, corners, handles, line, locked}], editing: {frame, caret, rects, ends},
  /// rubber, dragging, moving, size}.
  Map<String, dynamic> overlays() => _timed('overlays', () => _map(_overlays()));

  /// The slide's right-click menu (`slide` ≥ 0: a navigator slide's).
  List<dynamic> contextMenu([int slide = -1]) => (_json(_contextMenu(slide)) as List?) ?? [];

  /// A toolbar popover's contents (View, Media: menu items; AddSlide: the layouts).
  dynamic popover(String id) => _str(id, (p) => _json(_popover(p)));
  void action(String a) => _timed('action $a', () => _str(a, _action));

  // ---- typing ----
  void text(String s) => _str(s, _text);
  void key(String name, {bool shift = false, bool ctrl = false, bool alt = false}) => _str(name, (p) => _key(p, shift, ctrl, alt));
  /// Edit > Paste of [s], with [html], the clipboard's rich text beside it (`clipboardHtml`):
  /// its bold, italic, lists… come along, as on the desktop.
  void paste(String s, {String? html}) => html == null || html.isEmpty ? _str(s, _paste) : _str(s, (t) => _str(html, (h) => _pasteHtml(t, h)));
  String? copied() {
    final p = _copied();
    return p == nullptr ? null : _take(p);
  }

  // ---- commands and state ----
  List<dynamic> menus() => (_json(_menus()) as List?) ?? [];
  void run(String command) => _timed('run $command', () => _str(command, _run));
  void toolbar(String id) => _timed('toolbar $id', () => _str(id, _toolbar));
  Map<String, dynamic> status() => _timed('status', () => _map(_status()));
  Map<String, dynamic> chrome() => _timed('chrome', () => _map(_chrome()));

  final _thumbs = <int, ui.Image?>{};

  /// A picture of the document's (its data id), at most `max` pixels across (kept).
  Future<ui.Image?> thumbnail(int data, {int max = 192}) async {
    if (_thumbs.containsKey(data)) return _thumbs[data];
    final len = calloc<Uint32>();
    Uint8List? png;
    try {
      final p = _thumbnail(data, max, len);
      if (p != nullptr) {
        png = Uint8List.fromList(p.asTypedList(len.value));
        _freeBytes(p, len.value);
      }
    } finally {
      calloc.free(len);
    }
    if (png == null) return _thumbs[data] = null;
    final codec = await ui.instantiateImageCodec(png);
    return _thumbs[data] = (await codec.getNextFrame()).image;
  }

  /// The inspector: which pane shows and its controls' values.
  Map<String, dynamic> inspector() => _timed('inspector', () => _map(_inspector()));

  /// Changes an inspector control (`key` as inspector() names it; "dlg.<window>.<button>" for
  /// the windows').
  void inspectorSet(String key, Object? value) => _str(key, (k) => _str(jsonEncode(value), (v) => _inspectorSet(k, v)));

  // ---- the slideshow ----

  /// {slide, step, steps, count, transition, builds, notes, end, size}, or null when not playing.
  Map<String, dynamic>? show() => _json(_show()) as Map<String, dynamic>?;

  /// "start:<i>", "next", "prev", "go:<i>", "end".
  void showGo(String how) => _str(how, _showGo);

  /// Slide `index` at build `step`, `w` × `h` pixels.
  Future<ui.Image?> showFrame(int index, int step, int w, int h) => _image(w, h, (b) => _showFrame(index, step, b, w, h));

  /// The current slide's presenter notes: {text}.
  Map<String, dynamic> notes() => _timed('notes', () => _map(_notes()));

  /// View > Outline: [{slide, title: {storage, text}?, texts: [{storage, text}], skipped}].
  List<dynamic> outline() => (_json(_outline()) as List?) ?? const [];

  /// Web pages the engine asked to open since the last call.
  List<String> urls() => [for (final u in (_json(_urls()) as List?) ?? const []) u as String];

  /// Background work finishing (kd_status "busy"): non-zero when something was waiting.
  int tick() => _tick();

  // ---- the desktop's show, drawn here from its triangles (kn-app showapi.rs) ----

  /// Starts the show at slide `index` (`rehearse`: Rehearse Slideshow).
  void playStart(int index, {bool rehearse = false}) => _playStart(index, rehearse);

  /// One frame of the show on a `w` × `h` point screen after `input` (taps, keys): its bytes
  /// (showapi.rs), null when the show isn't playing.
  Uint8List? playFrame(double w, double h, double ppp, List<Map<String, Object>> input) {
    final len = calloc<Uint32>();
    try {
      final p = _timed('playFrame', () => _str(jsonEncode(input), (i) => _playFrame(w, h, ppp, i, len)));
      if (p == nullptr) return null;
      final b = Uint8List.fromList(p.asTypedList(len.value));
      _freeBytes(p, len.value);
      return b;
    } finally {
      calloc.free(len);
    }
  }

  /// {slide, step, steps, count, rehearse, timer, animating, notes, next, size, repaint}, null
  /// when the show isn't playing.
  Map<String, dynamic>? playStatus() => _json(_playStatus()) as Map<String, dynamic>?;
  void playStop() => _playStop();
}

/// The HTML the system clipboard holds beside its text (Android: a page or a document copied
/// with its formatting, read by MainActivity), for Paste; null when it holds none.
Future<String?> clipboardHtml() async {
  try {
    return await const MethodChannel('app.bramble.keydeck/open').invokeMethod<String>('clipHtml');
  } catch (_) {
    return null;
  }
}
