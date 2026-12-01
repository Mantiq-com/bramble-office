// Nothing typed is lost, and the app comes back where it was (the same file in each app, as
// doc_files.dart): a changed document is saved by itself a moment after the last change and
// whenever the app leaves the screen, a new one under its name in the app's folder (so File >
// Open… and the chooser's recent documents list it); and what was open, and where the view was,
// is written down (the session), so a start after Android closed the app opens it again instead
// of the chooser.
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/widgets.dart';

import 'doc_files.dart';

/// Where a changed document is saved by itself: where it is, when that's in the app's folder or
/// it's a copy another app handed over (File > Save still writes that one back); otherwise under
/// a free name in the app's folder: a new document by its title (in `ext`, the app's own
/// format), one opened from elsewhere by its own name.
String autosavePath({required String folder, required String? path, required String title, required String ext, bool handedOver = false}) {
  final own = path != null && writable.contains(extOf(path));
  if (own && (handedOver || inFolder(folder, path))) return path;
  final name = path ?? title;
  // (a title is cut at a dot only when that's a document's extension: "Mr. Smith" stays whole)
  var stem = path != null || openable.contains(extOf(name)) ? stemOf(name) : name;
  stem = stem.replaceAll(RegExp(r'[/\\:\x00-\x1f]'), ' ').trim();
  if (stem.isEmpty || stem.startsWith('.')) stem = 'Untitled';
  return freeName(folder, stem, own ? extOf(path) : ext);
}

/// Whether a document is at `path` (a file, or a folder: a document saved as a package).
bool _there(String path) => FileSystemEntity.typeSync(path) != FileSystemEntityType.notFound;

/// What was open when the app left the screen: the document, where its view was (the app's own
/// words: a scroll and zoom, a slide, a sheet), and where it came from when another app handed
/// it over.
class Session {
  const Session({required this.path, this.place = const {}, this.from});
  final String path;
  final Map<String, dynamic> place;
  final Incoming? from;

  Map<String, dynamic> toJson() => {
        'path': path,
        'place': place,
        if (from != null) 'from': {'name': from!.name, 'uri': from!.uri, 'writable': from!.writable},
      };

  /// The session in `file` to open again, null when there's none or its document is gone. It's
  /// marked as being opened: if the app dies opening it, the next start doesn't try again.
  static Session? take(File file) {
    try {
      if (!file.existsSync()) return null;
      final j = jsonDecode(file.readAsStringSync()) as Map<String, dynamic>;
      final path = j['path'] as String?;
      if (path == null || j['opening'] == true || !_there(path)) {
        file.deleteSync();
        return null;
      }
      file.writeAsStringSync(jsonEncode({...j, 'opening': true}));
      final f = j['from'] as Map<String, dynamic>?;
      return Session(
        path: path,
        place: (j['place'] as Map?)?.cast<String, dynamic>() ?? const {},
        from: f == null ? null : Incoming(path: path, name: f['name'] as String? ?? path.split('/').last, uri: f['uri'] as String? ?? '', writable: f['writable'] == true),
      );
    } catch (_) {
      try {
        file.deleteSync();
      } catch (_) {}
      return null;
    }
  }
}

class AutoSaver with WidgetsBindingObserver {
  AutoSaver({
    required this.folder,
    required this.session,
    required this.ext,
    required this.status,
    required this.save,
    this.place,
    this.from,
    this.onSaved,
    this.typing,
    this.delay = const Duration(seconds: 3),
  });

  /// The app's folder in Bramble: where new documents go.
  final String folder;

  /// The session's file.
  final File session;

  /// The app's own format (a new document's extension).
  final String ext;

  /// The open document as the engine tells it: {edited, path, title}.
  final Map<String, dynamic> Function() status;

  /// The engine's save to a path.
  final void Function(String path) save;

  /// Where the view is now, for the session.
  final Map<String, dynamic> Function()? place;

  /// Where the document at a path came from, when another app handed it over.
  final Incoming? Function(String? path)? from;

  /// A document was saved by itself, at `path`.
  final void Function(String path)? onSaved;

  /// Something is being typed that isn't in the document until it's entered (a cell's editor):
  /// saving enters it, so it's left alone while the app stays on screen, and entered and saved
  /// when the app leaves it.
  final bool Function()? typing;

  /// How long after the last change it's saved.
  final Duration delay;

  /// Off until the last session is open again (or there was none): leaving the app meanwhile
  /// doesn't forget it.
  bool ready = false;

  Timer? _timer;

  void start() => WidgetsBinding.instance.addObserver(this);

  void dispose() {
    _timer?.cancel();
    WidgetsBinding.instance.removeObserver(this);
  }

  /// After anything that may have changed the document: saved a little later.
  void changed() {
    if (!ready || status()['edited'] != true) return;
    _timer?.cancel();
    _timer = Timer(delay, _due);
  }

  void _due() {
    _timer = null;
    // (mid-entry: once it's entered, that change brings this back)
    if (typing?.call() == true) return;
    flush();
  }

  /// Saves the document now if it changed since it was saved; where to (null: nothing to save,
  /// or it couldn't be).
  String? saveNow() {
    _timer?.cancel();
    _timer = null;
    if (!ready) return null;
    final s = status();
    if (s['edited'] != true && typing?.call() != true) return null;
    final path = s['path'] as String?;
    final to = autosavePath(folder: folder, path: path, title: s['title'] as String? ?? '', ext: ext, handedOver: from?.call(path) != null);
    try {
      save(to);
    } catch (_) {
      return null;
    }
    if (!_there(to)) return null;
    onSaved?.call(to);
    return to;
  }

  /// Writes down what's open and where (nothing open that has a file: no session).
  void remember() {
    if (!ready) return;
    final path = status()['path'] as String?;
    try {
      if (path == null) {
        if (session.existsSync()) session.deleteSync();
        return;
      }
      session.writeAsStringSync(jsonEncode(Session(path: path, place: place?.call() ?? const {}, from: from?.call(path)).toJson()));
    } catch (_) {}
  }

  /// Before the document leaves the screen (the app does, another document opens over it, its
  /// tab closes): saved now, and the session written.
  void flush() {
    saveNow();
    remember();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state != AppLifecycleState.resumed) flush();
  }
}
