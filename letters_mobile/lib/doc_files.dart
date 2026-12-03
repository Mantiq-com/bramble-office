// Documents other apps hand over (Open with, a file manager's tap, Share; DocumentFiles.kt): the
// copy the app opens and where it came from, so File > Save writes back to the original when the
// app may, and otherwise saves a copy in the app's own folder (said in the message pill). The
// app's folder is <the app's documents>/Bramble/<App>, the one Settings > Sync keeps in step with
// the computers' Documents/Bramble/<App>.
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:path_provider/path_provider.dart';

/// The app's name: its folder in Bramble, its channels.
const appName = 'Letters';

/// What the engine opens, by extension.
const openable = {'docx', 'pages', 'rtf', 'txt', 'md'};

/// Ones that open as another kind: a Word template's contents are a document's.
const aliases = {'dotx': 'docx'};

/// The extension for a name that has none, by its type.
const byMime = {
  'application/vnd.openxmlformats-officedocument.wordprocessingml.document': 'docx',
  'application/vnd.openxmlformats-officedocument.wordprocessingml.template': 'docx',
  'application/vnd.apple.pages': 'pages',
  'application/x-iwork-pages-sffpages': 'pages',
  'application/rtf': 'rtf',
  'text/rtf': 'rtf',
  'text/plain': 'txt',
  'text/markdown': 'md',
};

/// What Save writes in the document's own format (the rest are imported: saved as Letters').
const writable = {'docx', 'pages'};

/// A file's extension, lower case ('' when none).
String extOf(String name) {
  final base = name.split('/').last;
  final dot = base.lastIndexOf('.');
  return dot > 0 ? base.substring(dot + 1).toLowerCase() : '';
}

/// A name without its extension.
String stemOf(String name) {
  final base = name.split('/').last;
  final dot = base.lastIndexOf('.');
  return dot > 0 ? base.substring(0, dot) : base;
}

/// The name to open a document handed over as `name` (of type `mime`) under: itself, or with
/// the extension the engine reads it by; null when it isn't one the app opens.
String? openName(String name, String? mime) {
  final ext = extOf(name);
  if (openable.contains(ext)) return name;
  final alias = aliases[ext];
  if (alias != null) return '${stemOf(name)}.$alias';
  final m = byMime[(mime ?? '').toLowerCase().split(';').first.trim()];
  return m == null ? null : '$name.$m';
}

/// `stem.ext` in `dir`, or "stem 2.ext", "stem 3.ext"… when that's taken.
String freeName(String dir, String stem, String ext) {
  for (var n = 1;; n++) {
    final p = '$dir/${n == 1 ? stem : '$stem $n'}.$ext';
    if (FileSystemEntity.typeSync(p) == FileSystemEntityType.notFound) return p;
  }
}

/// Whether `path` is in the folder `dir`.
bool inFolder(String dir, String path) => path.startsWith(dir.endsWith('/') ? dir : '$dir/');

/// The app's folder in Bramble (made when missing), and Bramble's.
Future<(String root, String folder)> appFolder() async {
  final root = '${(await getApplicationDocumentsDirectory()).path}/Bramble';
  final folder = '$root/$appName';
  try {
    Directory(folder).createSync(recursive: true);
  } catch (_) {}
  return (root, folder);
}

/// A document another app handed over: the copy opened here, and the original (a content:// or
/// file:// address) when Save may write it back.
class Incoming {
  const Incoming({required this.path, required this.name, required this.uri, required this.writable});
  final String path, name, uri;

  /// The provider lets the app write there, and Save writes this format.
  final bool writable;
}

class DocFiles {
  final _ch = MethodChannel('app.bramble.${appName.toLowerCase()}/files');

  /// The copies opened here: where each came from.
  final _from = <String, Incoming>{};

  /// A document handed over (to open), and one that couldn't be (what to say).
  void Function(Incoming)? onIncoming;
  void Function(String)? onError;

  /// Where the document at `path` came from (null: not from another app, or no longer).
  Incoming? from(String? path) => path == null ? null : _from[path];

  /// A document opened again after the app was closed: where it came from, as it was.
  void restore(Incoming i) => _from[i.path] = i;

  /// Saved elsewhere since: no longer written back.
  void forget(String path) => _from.remove(path);

  /// The document the app was started with, then the ones handed over while it runs.
  Future<void> start() async {
    if (!Platform.isAndroid) return;
    _ch.setMethodCallHandler((c) async {
      if (c.method == 'incoming') got(c.arguments);
      return null;
    });
    try {
      got(await _ch.invokeMethod<Object?>('incoming'));
    } on PlatformException catch (_) {}
  }

  /// DocumentFiles' answer: {path, name, mime, uri, writable} or {error, name}.
  void got(Object? a) {
    if (a is! Map) return;
    final name = a['name'] as String? ?? '';
    if (a['error'] != null) return onError?.call('Couldn’t open “$name”: ${a['error']}');
    var path = a['path'] as String;
    final want = openName(name, a['mime'] as String?);
    if (want == null) return onError?.call('$appName can’t open “$name”');
    if (want != name) {
      final to = '${File(path).parent.path}/$want';
      try {
        File(path).renameSync(to);
        path = to;
      } catch (_) {}
    }
    // (written back only in its own format: a template or a guessed name is saved as a copy)
    final same = extOf(name).isEmpty || extOf(name) == extOf(want);
    final inc = Incoming(path: path, name: want, uri: a['uri'] as String? ?? '', writable: a['writable'] == true && same && writable.contains(extOf(want)));
    _from[path] = inc;
    onIncoming?.call(inc);
  }

  /// The saved copy written over the original; whether it was.
  Future<bool> writeBack(Incoming i) async {
    try {
      return await _ch.invokeMethod<bool>('writeBack', {'uri': i.uri, 'path': i.path}) ?? false;
    } on PlatformException catch (_) {
      return false;
    }
  }

  /// This phone's name (sync's conflict copies say where they came from).
  Future<String?> device() async {
    if (!Platform.isAndroid) return null;
    try {
      return await _ch.invokeMethod<String>('device');
    } on PlatformException catch (_) {
      return null;
    }
  }
}
