// Keydeck for Android: Bramble Office's presentation app, its window as the desktop's (the menu
// bar, the floating toolbar, the slide navigator, the slide, the inspector at the right) made
// in Flutter. The presentations, editing logic and slide drawing are the desktop Keydeck's own
// (the Rust engine, engine.dart); nothing on screen is drawn by it but the slides' content.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:file_picker/file_picker.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:path_provider/path_provider.dart';

import 'desktop/chooser.dart';
import 'desktop/colors.dart' show appShot;
import 'desktop/inspector.dart';
import 'desktop/inspector_parts.dart';
import 'desktop/layout_grid.dart';
import 'desktop/look.dart';
import 'desktop/menubar.dart';
import 'desktop/navigator.dart';
import 'desktop/opening.dart';
import 'desktop/popovers.dart' show showChartPopover, showShapePopover, showTablePopover;
import 'desktop/scale.dart';
import 'desktop/show.dart';
import 'desktop/slide.dart';
import 'desktop/slide_view.dart';
import 'desktop/tabbar.dart';
import 'desktop/views.dart';
import 'desktop/toolbar.dart';
import 'desktop/touch_menu.dart';
import 'desktop/widgets.dart';
import 'desktop/windows.dart';
import 'autosave.dart';
import 'doc_files.dart';
import 'engine.dart';
import 'sync.dart';
import 'remote/remote.dart';
import 'test_snap.dart';

/// (automated checks: typing and keys as the on-screen keyboard's, test_snap.dart)
void Function(String)? _typeHook, _keyHook;

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  // (errors to stderr too: the automated checks read them)
  FlutterError.onError = (d) {
    FlutterError.presentError(d);
    stderr.writeln('FLUTTER ERROR: ${d.exceptionAsString()}\n${d.stack}');
  };
  final home = (await getApplicationSupportDirectory()).path;
  final engine = Engine();
  engine.start(home);
  // KEYDECK_OPEN=<file> (automated checks): a presentation open at the start
  final open = Platform.environment['KEYDECK_OPEN'];
  if (open != null) {
    final err = engine.open(open);
    if (err != null) stderr.writeln('KEYDECK_OPEN: $err');
  }
  // what was open last time opens again, in place of the theme chooser (autosave.dart)
  final sessionFile = File('$home/session.json');
  final session = open != null ? null : Session.take(sessionFile);
  runApp(RepaintBoundary(key: appShot, child: KeydeckApp(engine: engine, sessionFile: sessionFile, session: session)));
  startTestSnapshots(appShot, type: (t) => _typeHook?.call(t), key: (k) => _keyHook?.call(k), phoneSize: (z) => testPhone.value = z);
}

class KeydeckApp extends StatelessWidget {
  const KeydeckApp({super.key, required this.engine, required this.sessionFile, this.session});
  final Engine engine;
  final File sessionFile;
  final Session? session;

  @override
  Widget build(BuildContext context) => MaterialApp(
        title: 'Keydeck',
        debugShowCheckedModeBanner: false,
        theme: ThemeData(useMaterial3: true, fontFamily: 'Carlito', splashFactory: NoSplash.splashFactory),
        // (Settings > Scaling: everything, menus and windows too)
        builder: (ctx, child) => _testPhone(UiScaled(child: _testKeyboard(child ?? const SizedBox()))),
        home: DocScreen(engine: engine, sessionFile: sessionFile, session: session),
      );
}

/// KEYDECK_PHONE=`w`x`h` (the automated checks): the app in a box that size at the window's top
/// left, as a phone's screen (the script's `phone w h` changes it, as folding or turning does).
final testPhone = ValueNotifier<Size?>(() {
  final m = RegExp(r'^(\d+)x(\d+)$').firstMatch(Platform.environment['KEYDECK_PHONE'] ?? '');
  return m == null ? null : Size(double.parse(m[1]!), double.parse(m[2]!));
}());

Widget _testPhone(Widget child) {
  if (testPhone.value == null) return child;
  return ValueListenableBuilder<Size?>(
    valueListenable: testPhone,
    builder: (ctx, size, _) => ColoredBox(
      color: const Color(0xFF000000),
      child: Align(
        alignment: Alignment.topLeft,
        child: SizedBox.fromSize(size: size, child: ClipRect(child: MediaQuery(data: MediaQuery.of(ctx).copyWith(size: size), child: child))),
      ),
    ),
  );
}

/// KEYDECK_KEYBOARD=`points` (the automated checks): an on-screen keyboard that tall, as
/// MediaQuery's viewInsets, drawn as a grey block.
Widget _testKeyboard(Widget child) {
  final k = double.tryParse(Platform.environment['KEYDECK_KEYBOARD'] ?? '');
  if (k == null) return child;
  return Builder(builder: (ctx) {
    final mq = MediaQuery.of(ctx);
    return Stack(children: [
      MediaQuery(data: mq.copyWith(viewInsets: mq.viewInsets.copyWith(bottom: k)), child: child),
      Positioned(left: 0, right: 0, bottom: 0, height: k, child: const ColoredBox(color: Color(0xFF8E8E93))),
    ]);
  });
}

/// Whether the screen is a phone's (the phone layout: Settings > Layout, Automatic: an Android
/// screen under 600 points on its short side, judged by the screen's own size, before Settings
/// > Scaling). KEYDECK_PHONE counts as one.
bool isCompact(BuildContext context, Map<String, dynamic> chrome) {
  // (the size read through MediaQuery: folding, unfolding or turning the phone builds the
  // screen again, the slide list moving between the side and the foot there and then)
  MediaQuery.sizeOf(context);
  final layout = (chrome['uiLayout'] as num?)?.toInt() ?? 0;
  if (layout == 1) return true;
  if (layout != 0) return false;
  // (the test screen's own size, as a device's before Settings > Scaling)
  final test = testPhone.value;
  if (test != null) return test.shortestSide < 600;
  final view = View.of(context);
  return chrome['android'] == true && (view.physicalSize / view.devicePixelRatio).shortestSide < 600;
}

class DocScreen extends StatefulWidget {
  const DocScreen({super.key, required this.engine, required this.sessionFile, this.session});
  final Engine engine;

  /// Where what's open is written down, and what was open last time (to open again).
  final File sessionFile;
  final Session? session;

  @override
  State<DocScreen> createState() => _DocScreenState();
}

class _DocScreenState extends State<DocScreen> {
  Engine get e => widget.engine;
  final _doc = GlobalKey<SlideViewState>();

  /// Inside the window's look: where popovers open from.
  final _popCtx = GlobalKey();

  Map<String, dynamic> _status = {};
  int _rev = 0;

  /// The message pill's text (the engine's message, shown for its 4 seconds).
  String? _message;
  Timer? _messageTimer, _busyTimer;

  /// The phone layout last frame (null before the first); the first frame.
  bool? _wasCompact;
  bool? _wasInspector;
  bool _firstFrame = true;
  Map<String, dynamic> _chrome = {};
  Map<String, dynamic> _nav = {};
  Map<String, dynamic> _geo = {};
  List<dynamic> _menuData = [];

  /// The theme chooser's themes and recent presentations (shown when nothing's open).
  Map<String, dynamic>? _themes;

  /// Presentations other apps hand over (Open with), and Save writing back to them.
  final _files = DocFiles();

  /// The app's folder in Bramble (Settings > Sync keeps it in step with the computers').
  String? _folder;

  /// Settings > Sync: the app's folder kept in step with the server (null until it's found).
  SyncRunner? _sync;

  /// Changes saved by themselves, and what's open remembered for the next start (autosave.dart).
  AutoSaver? _auto;

  /// The last session is open again (or there was none).
  bool _restored = false;

  @override
  void initState() {
    super.initState();
    _read();
    appFolder().then((r) async {
      _folder = r.$2;
      _auto = AutoSaver(
        folder: r.$2,
        session: widget.sessionFile,
        ext: 'key',
        status: () => _status,
        save: e.save,
        // (saving ends a text's editing: not while it's typed in, but when the app is left)
        typing: () => _status['editingText'] == true,
        place: () => {'slide': _current},
        from: _files.from,
        onSaved: (path) {
          // (the engine's "Saved <path>": it saved by itself, nothing to say)
          e.action('msg:');
          _sync?.saved(path);
          _read();
          _refreshAll();
        },
      )
        ..ready = _restored
        ..start();
      final device = await _files.device();
      if (!mounted) return;
      setState(() => _sync = SyncRunner(root: r.$1, device: device, open: () => _status['path'] as String?, onChanged: _synced)..start());
    });
    _files.onIncoming = (inc) {
      if (mounted) _openFile(inc.path);
    };
    _files.onError = (m) {
      if (mounted) _toast(m);
    };
    // the last session's presentation first, then one another app starts the app with
    final last = widget.session;
    if (last == null) {
      _restored = true;
      WidgetsBinding.instance.addPostFrameCallback((_) => _files.start());
    } else {
      if (last.from != null) _files.restore(last.from!);
      WidgetsBinding.instance.addPostFrameCallback((_) async {
        await _openFile(last.path);
        if (!mounted) return;
        // back on the slide it was left at (when the presentation did open)
        final slide = last.place['slide'];
        if (_status['path'] == last.path && slide is int && slide > 0) {
          e.action('slide:$slide');
          _refreshAll();
        }
        _restored = true;
        _auto?.ready = true;
        _auto?.remember();
        _files.start();
      });
    }
    _typeHook = (t) {
      // into a focused field of a window, else the slide
      final field = FocusManager.instance.primaryFocus?.context?.findAncestorStateOfType<EditableTextState>();
      if (field == null || field.context.findAncestorStateOfType<SlideViewState>() != null) return _doc.currentState?.typeForTest(t);
      final v = field.textEditingValue.text + t;
      field.userUpdateTextEditingValue(TextEditingValue(text: v, selection: TextSelection.collapsed(offset: v.length)), SelectionChangedCause.keyboard);
    };
    _keyHook = (k) {
      if (k.startsWith('menu:')) {
        _run(k.substring(5));
        return;
      }
      // an engine action ("action:slide:2")
      if (k.startsWith('action:')) {
        _popAction(k.substring(7));
        return;
      }
      if (k.startsWith('toolbar:')) {
        _toolbarButton(k.substring(8), Rect.fromLTWH(MediaQuery.of(context).size.width - 60, 40, 40, 30));
        return;
      }
      // an inspector control: "set:<key>=<json>"
      if (k.startsWith('set:')) {
        final kv = k.substring(4);
        final i = kv.indexOf('=');
        Object? v;
        try {
          v = jsonDecode(kv.substring(i + 1));
        } catch (_) {
          v = kv.substring(i + 1);
        }
        e.inspectorSet(kv.substring(0, i), v);
        _refreshAll();
        return;
      }
      e.key(k);
      _refreshAll();
    };
  }

  @override
  void dispose() {
    _sync?.dispose();
    _auto?.dispose();
    super.dispose();
  }

  /// A sync brought documents in or moved some: what lists them follows.
  void _synced() {
    if (!mounted) return;
    // (the chooser's recent presentations read again)
    _themes = null;
    _refreshAll();
  }

  void _read() {
    _status = e.status();
    _chrome = e.chrome();
    // (after the frame: the scale is applied above this screen)
    final pct = (_chrome['uiScale'] as num?)?.toInt() ?? 0;
    if (pct != uiScale.value) WidgetsBinding.instance.addPostFrameCallback((_) => uiScale.value = pct);
    // (Android: no Window menu; minimizing, zooming and full screen are the system's there)
    _menuData = [for (final m in e.menus()) if (!(Platform.isAndroid && m['label'] == 'Window')) m];
    // Play > Keydeck Remote…: this device as the remote of a Keydeck on a computer
    for (final m in _menuData) {
      if (m['label'] == 'Play') {
        (m['kids'] as List).addAll([
          {'separator': true},
          {'label': 'Keydeck Remote…', 'command': '__remote', 'enabled': true},
        ]);
      }
    }
    _nav = e.navigator();
    _geo = e.geometry();
    if (_status['open'] != true || _status['changingTheme'] == true) {
      _themes ??= e.themes();
    } else {
      _themes = null;
    }
  }

  /// After the presentation, selection or caret changed: the chrome and menus follow, what was
  /// copied goes to the clipboard, a message shows.
  void _changed() {
    final before = _status['message'];
    final copied = e.copied();
    if (copied != null) Clipboard.setData(ClipboardData(text: copied));
    setState(() {
      _read();
      _rev++;
    });
    // background work (opening, a web video's details, pictures for a gallery): polled until done
    if (_status['busy'] == true && _busyTimer == null) {
      _busyTimer = Timer.periodic(const Duration(milliseconds: 150), (_) {
        if (e.tick() != 0) _refreshAll();
        if (e.status()['busy'] != true) {
          _busyTimer?.cancel();
          _busyTimer = null;
          _refreshAll();
        }
      });
    }
    _openUrls();
    final msg = _status['message'] as String?;
    if (msg != null && msg != before) {
      _message = msg;
      _messageTimer?.cancel();
      _messageTimer = Timer(const Duration(seconds: 4), () {
        e.action('msg:');
        if (mounted) setState(() => _message = null);
      });
    }
    _auto?.changed();
  }

  /// Web pages and mail links the engine opened (a link in the show, Support Development…):
  /// the system's browser or mail app (MainActivity "open").
  void _openUrls() {
    for (final u in e.urls()) {
      const MethodChannel('app.bramble.keydeck/open').invokeMethod('url', u).catchError((_) => null);
    }
  }

  void _refreshAll() {
    final d = _doc.currentState;
    if (d != null && _status['open'] == true) {
      d.refresh();
    } else {
      _changed();
    }
  }

  /// A message in the desktop's message pill (as app.notify).
  void _toast(String s) {
    _messageTimer?.cancel();
    setState(() => _message = s);
    _messageTimer = Timer(const Duration(seconds: 4), () {
      if (mounted) setState(() => _message = null);
    });
  }

  // ---- files ----

  /// File > Open…: the documents in the app's folder (Settings > Sync keeps it in step), then
  /// Other Files… for the system's picker; straight to the picker while the folder is empty.
  Future<void> _open() async {
    final docs = _sync?.documents() ?? const <(String, String)>[];
    if (!Platform.isAndroid || docs.isEmpty || !mounted) return _browse();
    final size = MediaQuery.of(context).size;
    await showTouchMenu(context, Look(_chrome), Rect.fromLTWH(size.width / 2, DesktopMenuBar.height + 6, 0, 0), [
      {'label': 'In Bramble \u203a $appName', 'note': true},
      for (final (path, name) in docs.take(60)) {'label': name, 'action': 'open:$path', 'enabled': true},
      {'separator': true},
      {'label': 'Other Files\u2026', 'action': 'browse', 'enabled': true},
    ], (i) {
      final a = i['action'] as String? ?? '';
      if (a == 'browse') {
        _browse();
      } else if (a.startsWith('open:')) {
        _openFile(a.substring(5));
      }
    }, centered: true);
  }

  /// The system's file picker.
  Future<void> _browse() async {
    final f = await FilePicker.pickFile(type: FileType.any);
    if (f?.path == null) return;
    await _openFile(f!.path!);
  }

  /// Opens a presentation on the engine's own thread, the desktop's "Opening…" panel showing
  /// once it takes a moment.
  Future<void> _openFile(String path) async {
    // (the presentation open now is saved first: this one opens in a tab beside it)
    _auto?.flush();
    final err = await openWithPanel(context, e, Look(_chrome), path);
    if (!mounted) return;
    if (err != null) _toast("Couldn't open it: $err");
    _refreshAll();
  }

  /// File > Save: a presentation another app handed over goes back to it; one in the app's
  /// folder is saved where it is; the rest where the system's picker says. Whether it was saved.
  Future<bool> _save() async {
    final path = _status['path'] as String?;
    final from = _files.from(path);
    if (from != null) return _saveBack(from);
    final folder = _folder;
    if (path != null && folder != null && inFolder(folder, path) && writable.contains(extOf(path))) {
      final err = e.save(path);
      // (the engine's "Saved <path>": the pill says it shorter)
      e.action('msg:');
      _toast(err == null ? 'Saved' : "Couldn't save: $err");
      _sync?.saved(path);
      _refreshAll();
      return err == null;
    }
    return _saveAs(_status['pptx'] == true ? 'pptx' : 'key');
  }

  /// A presentation from another app: written back when the provider lets the app write there,
  /// otherwise saved as a copy in the app's folder (and from then on that copy is the one).
  Future<bool> _saveBack(Incoming from) async {
    if (from.writable) {
      final err = e.save(from.path);
      e.action('msg:');
      if (err == null && File(from.path).existsSync() && await _files.writeBack(from)) {
        _toast('Saved');
        _refreshAll();
        return true;
      }
    }
    final folder = _folder ?? (await appFolder()).$2;
    final out = freeName(folder, stemOf(from.name), _status['pptx'] == true ? 'pptx' : 'key');
    final err = e.save(out);
    e.action('msg:');
    _files.forget(from.path);
    _refreshAll();
    if (err != null || !File(out).existsSync()) {
      _toast("Couldn't save${err == null ? '' : ': $err'}");
      return false;
    }
    _sync?.saved(out);
    _toast('\u201c${from.name}\u201d can\u2019t be changed from here: saved a copy in Keydeck\u2019s folder, \u201c${out.split('/').last}\u201d');
    return true;
  }

  /// Saves (or exports) through the system's save picker; whether it was saved.
  Future<bool> _saveAs(String ext, {bool export = false}) async {
    final dir = await getTemporaryDirectory();
    final title = (_status['title'] as String? ?? 'Untitled').replaceAll(RegExp(r'\.(key|pptx)$'), '');
    final out = '${dir.path}/$title.$ext';
    final f = File(out);
    if (f.existsSync()) f.deleteSync();
    // (a copy for the system's picker: the presentation stays the one it was, saved where it is)
    final was = _status['path'] as String?;
    final err = export ? e.export(out) : e.save(out);
    if (!export && was != null && was != out && File(was).existsSync()) e.save(was);
    if (!export) e.action('msg:');
    if (err != null || !f.existsSync()) {
      _toast("Couldn't save${err == null ? '' : ': $err'}");
      return false;
    }
    final saved = await FilePicker.saveFile(fileName: '$title.$ext', bytes: await f.readAsBytes());
    if (saved != null) _toast('Saved');
    _refreshAll();
    return saved != null;
  }

  /// A presentation with unsaved changes asked to close: Save, Don't Save or Cancel.
  Future<void> _askUnsaved() async {
    final u = e.status()['unsaved'] as Map<String, dynamic>?;
    if (u == null || !mounted) return;
    final tab = u['tab'] as int;
    final look = Look(_chrome);
    final pick = await showDialog<String>(
      context: context,
      builder: (ctx) => AlertDialog(
        backgroundColor: look.panel,
        title: Text('Do you want to save the changes to \u201c${u['name']}\u201d?', style: Look.font(17, look.text, bold: true)),
        content: Text("Your changes will be lost if you don't save them.", style: Look.font(14, look.textDim)),
        actions: [
          TextButton(onPressed: () => Navigator.of(ctx).pop('discard'), child: Text("Don't Save", style: Look.font(15, look.accent))),
          TextButton(onPressed: () => Navigator.of(ctx).pop('keep'), child: Text('Cancel', style: Look.font(15, look.accent))),
          TextButton(onPressed: () => Navigator.of(ctx).pop('save'), child: Text('Save', style: Look.font(15, look.accent, bold: true))),
        ],
      ),
    );
    switch (pick) {
      case 'discard':
        e.action('tab:discard:$tab');
      case 'save':
        e.action('tab:keep');
        e.action('tab:select:$tab');
        _refreshAll();
        if (await _save()) e.action('tab:discard:$tab');
      default:
        e.action('tab:keep');
    }
    _refreshAll();
  }

  int get _current => (_geo['current'] as num?)?.toInt() ?? 0;

  void _play({bool rehearse = false}) {
    _doc.currentState?.hideKeyboard();
    e.playStart(_current, rehearse: rehearse);
    _refreshAll();
  }

  /// A menu command: the ones that need Android's file picker, the show or the view's zoom
  /// here, the rest as on the desktop.
  Future<void> _run(String cmd) async {
    final doc = _doc.currentState;
    switch (cmd) {
      case 'Open…':
        return _open();
      case '__remote':
        _doc.currentState?.hideKeyboard();
        await Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => const RemoteScreen()));
        return;
      case 'Save' || 'Save…':
        await _save();
        return;
      case 'Save As…' || 'Duplicate':
        await _saveAs(_status['pptx'] == true ? 'pptx' : 'key');
        return;
      case 'PDF…' || 'Export To > PDF…':
        await _saveAs('pdf', export: true);
        return;
      case 'PowerPoint…' || 'Export To > PowerPoint…':
        await _saveAs('pptx', export: true);
        return;
      case 'HTML…' || 'Export To > HTML…':
        await _saveAs('html', export: true);
        return;
      // the slides as pictures: PNGs in a .zip (one file for Android's save picker)
      case 'Images…' || 'Export To > Images…':
        await _saveAs('zip', export: true);
        return;
      // (Android has no printing of its own here: the PDF, to print from a PDF viewer)
      case 'Print…':
        await _saveAs('pdf', export: true);
        return;
      case 'Movie…' || 'Animated GIF…' || 'Export To > Movie…' || 'Export To > Animated GIF…':
        return _toast('Movies and GIFs are made with ffmpeg, which Android doesn\u2019t have: export a PDF or images instead');
      case 'Image Gallery':
        final paths = [for (final f in await FilePicker.pickFiles(type: FileType.image)) if (f.path != null) f.path!];
        if (paths.isNotEmpty) e.action('gallery:${paths.join('\n')}');
        return _refreshAll();
      // the desktop's media browsers: Android's own pickers
      case 'Show Photo and Video Browser':
        return _popAction('media:Choose Photo or Video…');
      case 'Show Music Browser':
        return _popAction('media:Choose Music…');
      case 'Choose File' || 'Choose…':
        return _popAction('media:Choose Photo or Video…');
      // a new presentation in a tab of its own: the theme chooser shows there
      case 'New…':
        _auto?.flush();
        e.action('tab:new');
        return _refreshAll();
      case 'Close Tab' || 'Close Window' || 'Close All' || 'Close':
        // (it's saved by itself first: only one that couldn't be is asked about)
        _auto?.flush();
        e.action('close');
        _refreshAll();
        return _askUnsaved();
      case 'Paste' || 'Paste and Match Style':
        final c = await Clipboard.getData(Clipboard.kTextPlain);
        // (Paste: with its formatting; Paste and Match Style: the text alone)
        final html = cmd == 'Paste' ? await clipboardHtml() : null;
        e.paste(c?.text ?? '', html: html);
        return _refreshAll();
      case 'Zoom In' || 'Zoom > Zoom In':
        doc?.setZoom(doc.zoom * 1.25);
        return setState(() {});
      case 'Zoom Out' || 'Zoom > Zoom Out':
        doc?.setZoom(doc.zoom / 1.25);
        return setState(() {});
      case 'Actual Size' || 'Zoom > Actual Size':
        doc?.setZoom(1);
        return setState(() {});
      case 'Fit Slide' || 'Zoom > Fit Slide' || 'Zoom to Fit':
        doc?.setZoom(null);
        return setState(() {});
      case 'Play Slideshow' || 'Play':
        return _play();
      case 'Rehearse Slideshow':
        return _play(rehearse: true);
    }
    if (cmd.startsWith('open:')) {
      return _openFile(cmd.substring(5));
    } else {
      e.run(cmd);
    }
    _refreshAll();
  }

  // ---- toolbar ----

  void _toolbarButton(String id, Rect at) {
    _doc.currentState?.hideKeyboard();
    final look = Look(_chrome);
    switch (id) {
      case '__title':
        return;
      case 'Zoom':
        _zoomMenu(at);
      // (View: the sidebar button at the toolbar's left end; its menu hangs from the button's
      // edge, where centring it under the button would push it off the screen and centre it there)
      case 'View':
        showTouchMenu(context, look, at, e.popover('View') as List? ?? [], (i) => _popAction(i['action'] as String? ?? ''));
      case 'TSKToolbarItemMedia':
        showTouchMenu(context, look, at, e.popover('Media') as List? ?? [], (i) => _popAction(i['action'] as String? ?? ''), centered: true);
      case 'KNMacToolbarItemAddSlide':
        _layoutPicker(at);
      // Letters' popovers: the tables, the shapes, the charts in the theme's styles
      case 'TSKToolbarItemTable':
        _popAt((ctx) => showTablePopover(ctx, at));
      case 'TSKToolbarItemShape':
        _popAt((ctx) => showShapePopover(ctx, at, (e.popover('Shape') as Map<String, dynamic>?) ?? {}));
      case 'TSKToolbarItemChart':
        _popAt((ctx) => showChartPopover(ctx, at, (e.popover('Chart') as Map<String, dynamic>?) ?? {}));
      case 'TSKToolbarItemPlay':
        _play();
      default:
        e.toolbar(id);
        _refreshAll();
    }
  }

  /// The zoom menu: fit, then the zooms (the current one ticked), under the Zoom item.
  Future<void> _zoomMenu(Rect at) async {
    const zooms = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];
    final doc = _doc.currentState;
    final z = doc?.zoom ?? 1;
    await showTouchMenu(context, Look(_chrome), at, [
      {'label': 'Fit Slide', 'action': 'fit', 'checked': doc?.fitted ?? true},
      {'separator': true},
      for (final v in zooms) {'label': '${(v * 100).round()}%', 'action': '$v', 'checked': doc?.fitted == false && (v - z).abs() < 0.001},
    ], (i) {
      final v = i['action'] as String;
      doc?.setZoom(v == 'fit' ? null : double.parse(v));
      setState(() {});
    }, centered: true);
  }

  /// Add Slide: the theme's layouts as pictures, under the button.
  Future<void> _layoutPicker(Rect at) async {
    final data = e.popover('AddSlide') as Map<String, dynamic>?;
    if (data == null) return;
    final names = [for (final n in (data['layouts'] as List? ?? const [])) n as String];
    final aspect = (data['aspect'] as num?)?.toDouble() ?? 9 / 16;
    final ctx0 = _popCtx.currentContext;
    if (ctx0 == null) return;
    final pick = await showLayoutGrid(ctx0, at, e, names: names, aspect: aspect);
    if (pick != null) {
      e.action('layout:$pick');
      _refreshAll();
    }
  }

  Future<void> _popAt(Future<String?> Function(BuildContext ctx) show) async {
    _doc.currentState?.hideKeyboard();
    final ctx = _popCtx.currentContext;
    if (ctx == null) return;
    final a = await show(ctx);
    if (a != null) await _popAction(a);
  }

  void _menuAt(List<dynamic> items, Offset at) {
    _doc.currentState?.hideKeyboard();
    showTouchMenu(context, Look(_chrome), Rect.fromLTWH(at.dx, at.dy, 0, 0), items, (i) => _popAction(i['action'] as String? ?? ''));
  }

  /// A popover or menu item's action: picking files here first for the Media items.
  Future<void> _popAction(String a) async {
    Future<List<String>> pick(FileType t) async => [for (final f in await FilePicker.pickFiles(type: t)) if (f.path != null) f.path!];
    switch (a) {
      case 'media:Choose Photo or Video…':
        for (final p in await pick(FileType.media)) {
          e.action('insert:$p');
        }
      case 'media:Choose Music…':
        for (final p in await pick(FileType.audio)) {
          e.action('insert:$p');
        }
      case 'media:Choose File…':
        for (final p in await pick(FileType.any)) {
          e.action('insert:$p');
        }
      case 'media:Content Hub Shapes':
        e.action('hub:shapes');
      case 'tbcustomize':
        e.inspectorSet('dlg.customize.open', null);
      case 'play':
        return _play();
      default:
        if (a.startsWith('tbmode:')) {
          e.inspectorSet('dlg.customize.mode', int.parse(a.substring(7)));
          break;
        }
        if (a.startsWith('cmd:')) return _run(a.substring(4));
        e.action(a);
    }
    _refreshAll();
  }

  Widget _toolbar(List<dynamic> windows) {
    final z = _doc.currentState?.zoom;
    return DesktopToolbar(
      chrome: {..._chrome, 'zoom': ?z},
      onPressed: _toolbarButton,
      customizing: windows.any((w) => w['id'] == 'customize'),
      onItems: (ids) {
        e.inspectorSet('dlg.customize.items', {'items': ids});
        _refreshAll();
      },
      onDefaults: () {
        e.inspectorSet('dlg.customize.defaults', null);
        _refreshAll();
      },
      onLongPress: (at) => _menuAt([
        for (final (m, n) in const [(1, 'Icon and Text'), (2, 'Icon Only'), (3, 'Text Only')]) {'label': n, 'action': 'tbmode:$m', 'enabled': true, 'checked': _chrome['toolbarMode'] == m},
        {'separator': true},
        {'label': 'Customize Toolbar…', 'action': 'tbcustomize', 'enabled': true},
      ], at.bottomLeft),
    );
  }

  @override
  Widget build(BuildContext context) {
    final look = Look(_chrome);
    final open = _status['open'] == true;
    final showInspector = _status['inspector'] == true && open;
    final tbH = _chrome['showToolbar'] == false ? 0.0 : DesktopToolbar.height(_chrome);
    final windows = _status['windows'] as List? ?? const [];
    final classic = look.classic;
    final stripH = classic ? tbH : 0.0;
    final floatH = classic ? 0.0 : tbH;
    final compact = isCompact(context, _chrome);
    if (compact != _wasCompact) {
      final into = compact && _wasCompact != null;
      _wasCompact = compact;
      // into the phone form: the inspector closes (kn_ui form switched)
      if (into || (compact && _firstFrame)) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (_status['inspector'] == true) e.toolbar(_status['inspectorMode'] as String? ?? 'Format');
          _refreshAll();
        });
      }
    }
    _firstFrame = false;
    final size = _geo['size'] as List?;
    final slideSize = size == null ? const Size(1920, 1080) : Size((size[0] as num).toDouble(), (size[1] as num).toDouble());
    final showNav = open && _status['navigator'] == true;
    final playing = _status['playing'] == true;
    // the slide list and the inspector: narrower on Android (Letters' sidebarWidth, its touch
    // inspector); the inspector a sheet from the foot on a phone only (Letters' compact), a side
    // pane on an unfolded phone or a tablet. Where the slide would be left less than 420 points
    // beside both, opening the inspector hides the slide list (View > Slide Only; its toolbar
    // button brings it back).
    final navW = Platform.isAndroid ? 124.0 : 160.0;
    final inspW = Platform.isAndroid ? 260.0 : 300.0;
    final sheetInsp = compact;
    if (showInspector && _wasInspector != true && !compact && showNav && MediaQuery.of(context).size.width - navW - inspW < 420) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        e.run('Slide Only');
        _refreshAll();
      });
    }
    _wasInspector = showInspector;
    final navigator = Navigator2(engine: e, look: look, s: _nav, slide: slideSize, onChanged: _refreshAll, onAction: _popAction, horizontal: compact, topInset: compact ? 0 : floatH);
    return AnnotatedRegion<SystemUiOverlayStyle>(
      value: look.light ? SystemUiOverlayStyle.dark : SystemUiOverlayStyle.light,
      child: Scaffold(
        backgroundColor: look.header,
        body: Stack(children: [
          SafeArea(
            bottom: false,
            child: LookScope(
              look: look,
              child: Stack(children: [
                Column(key: _popCtx, children: [
                  // (the phone layout too: the whole bar, scrolling sideways, rather than one ☰ menu)
                  DesktopMenuBar(look: look, menus: _menuData, onCommand: _run),
                  if (stripH > 0) Container(height: stripH, color: look.header, child: _toolbar(windows)),
                  Expanded(
                    child: Stack(children: [
                      Row(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
                        // the navigator: down the left under the toolbar's band (a tablet), along the foot (a phone)
                        if (!compact) SlidePane(open: showNav, width: navW, fromLeft: true, child: navigator),
                        Expanded(
                          child: Column(children: [
                            // the presentations' tabs (two or more): under the toolbar's room
                            if (_status['tabs'] != null) ...[
                              SizedBox(height: floatH),
                              // (going to another tab, or closing this one: its presentation is saved first)
                              Listener(
                                onPointerDown: (_) => _auto?.flush(),
                                child: DocTabBar(engine: e, s: _status['tabs'] as Map<String, dynamic>, onChanged: () {
                                  _refreshAll();
                                  _askUnsaved();
                                }),
                              ),
                            ],
                            Expanded(
                              child: open && _status['view'] == 'LightTable'
                                  ? LightTable(engine: e, look: look, s: _nav, slide: slideSize, onChanged: _refreshAll, topInset: _status['tabs'] != null ? 0 : floatH)
                                  : open && _status['view'] == 'Outline'
                                  ? OutlineView(engine: e, look: look, revision: _rev, current: (_geo['current'] as num?)?.toInt() ?? 0, onChanged: _refreshAll, topInset: _status['tabs'] != null ? 0 : floatH)
                                  : open
                                  ? LayoutBuilder(
                                      // (the phone's sheet rests at half the room, over the filmstrip: the slide fits above it)
                                      builder: (ctx, box) => SlideView(key: _doc, engine: e, look: look, topInset: _status['tabs'] != null ? 0 : floatH, bottomInset: sheetInsp && showInspector ? (box.maxHeight + (compact && showNav ? 96 : 0)) * 0.5 - (compact && showNav ? 96 : 0) : 0, message: _message, onChanged: _changed, onMenuAction: _popAction),
                                    )
                                  : ColoredBox(color: look.canvas),
                            ),
                            if (open && _status['notes'] == true && (_status['view'] == 'Navigator' || _status['view'] == 'SlideOnly')) NotesPanel(engine: e, look: look, current: (_geo['current'] as num?)?.toInt() ?? 0, revision: _rev, onHide: () {
                              e.run('Hide Presenter Notes');
                              _refreshAll();
                            }),
                            if (open && _status['editingLayouts'] == true)
                              Container(
                                height: 44,
                                color: look.header,
                                padding: const EdgeInsets.symmetric(horizontal: 12),
                                child: Row(children: [
                                  Expanded(child: Text('Editing slide layouts — changes apply to every slide that uses the layout', maxLines: 2, style: Look.font(13, look.textDim))),
                                  TextButton(onPressed: () {
                                    e.action('layouts:done');
                                    _refreshAll();
                                  }, child: Text('Done', style: Look.font(15, look.accent, bold: true))),
                                ]),
                              ),
                            if (compact && showNav) Container(height: 96, decoration: BoxDecoration(border: Border(top: BorderSide(color: look.separator))), child: navigator),
                          ]),
                        ),
                        if (!sheetInsp) SlidePane(open: showInspector, width: inspW, child: Inspector(engine: e, look: look, topInset: floatH, revision: _rev, onChanged: _refreshAll)),
                      ]),
                      if (sheetInsp)
                        Positioned.fill(
                          child: InspectorSheet(
                            open: showInspector,
                            onClose: () {
                              e.toolbar(_status['inspectorMode'] as String? ?? 'Format');
                              _refreshAll();
                            },
                            child: Inspector(engine: e, look: look, topInset: 0, revision: _rev, onChanged: _refreshAll, sheet: true),
                          ),
                        ),
                      // File > Change Theme: the chooser over the open presentation
                      if (open && _status['changingTheme'] == true && _themes != null)
                        Positioned.fill(
                          top: floatH,
                          child: Chooser(
                            w: {
                              'title': 'Choose a new theme for this presentation',
                              'app': 'Keydeck',
                              'section': 'Themes',
                              'all': 'All Themes',
                              'templates': [for (final t in _themes!['themes'] as List) t['name']],
                              'previews': [for (final t in _themes!['themes'] as List) t['preview']],
                              'default': _themes!['default'],
                              'tile': const [176.0, 99.0],
                              'cancel': true,
                              'recent': const [],
                              'backdrop': look.canvas.toARGB32(),
                            },
                            press: (b, v) {
                              e.action(b == 'create' ? 'theme:$v' : 'theme:cancel');
                              _refreshAll();
                            },
                            onBrowse: () {},
                          ),
                        ),
                      // the theme chooser when nothing's open (welcome.rs), below the toolbar
                      if (!open && _themes != null)
                        Positioned.fill(
                          top: floatH,
                          child: Chooser(
                            w: {
                              'title': 'Choose a Theme',
                              'app': 'Keydeck',
                              'section': 'Themes',
                              'all': 'All Themes',
                              'hint': 'or open a Keynote or PowerPoint file',
                              'templates': [for (final t in _themes!['themes'] as List) t['name']],
                              'previews': [for (final t in _themes!['themes'] as List) t['preview']],
                              'default': _themes!['default'],
                              'tile': const [176.0, 99.0],
                              // (in a tab of its own, beside others: Cancel closes it)
                              'cancel': _status['tabs'] != null,
                              'recent': _themes!['recent'],
                              'backdrop': look.canvas.toARGB32(),
                            },
                            press: (b, v) {
                              if (b == 'create') {
                                final err = e.create(v as int);
                                if (err != null) _toast("Couldn't create it: $err");
                              }
                              if (b == 'cancel') e.action('close');
                              if (b == 'open') {
                                _openFile(v as String);
                                return;
                              }
                              _refreshAll();
                            },
                            onBrowse: _open,
                          ),
                        ),
                      if (floatH > 0) Positioned(top: 0, left: 0, right: 0, height: floatH, child: _toolbar(windows)),
                    ]),
                  ),
                ]),
                // the desktop's windows (Settings, the Content Hub, Customize Toolbar) over everything
                Positioned.fill(child: Windows(engine: e, windows: windows, toolbarBottom: DesktopMenuBar.height + tbH, compact: compact, savedColors: _status['savedColors'] as String? ?? '', onChanged: _refreshAll, sync: _sync)),
              ]),
            ),
          ),
          if (playing)
            Positioned.fill(
              child: SlideShow(
                engine: e,
                onEnd: _refreshAll,
              ),
            ),
        ]),
      ),
    );
  }
}
