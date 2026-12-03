// Nothing typed is lost and the app comes back where it was (autosave.dart): a changed document
// is saved by itself, a new one under its name in the app's folder, and what was open is opened
// again at the next start.
import 'dart:convert';
import 'dart:io';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:values/autosave.dart';
import 'package:values/doc_files.dart';

/// The engine as the autosave sees it: a document with a title, a path once saved, and
/// whether it changed since.
class FakeEngine {
  Map<String, dynamic> status = {'title': 'Untitled', 'edited': false, 'path': null};
  var saves = 0;
  var fails = false;

  void type() => status['edited'] = true;

  void save(String path) {
    saves++;
    if (fails) return;
    File(path).writeAsStringSync('saved $saves');
    status = {...status, 'path': path, 'title': path.split('/').last, 'edited': false};
  }
}

void main() {
  late Directory dir;
  late String folder;
  late File session;
  late FakeEngine engine;

  AutoSaver saver({bool Function()? typing, Incoming? Function(String?)? from}) => AutoSaver(
        folder: folder,
        session: session,
        ext: 'numbers',
        status: () => engine.status,
        save: engine.save,
        place: () => {'x': 12.0, 'y': 340.5, 'zoom': 1.5},
        typing: typing,
        from: from,
        delay: const Duration(seconds: 3),
      )..ready = true;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('values-autosave');
    folder = '${dir.path}/Bramble/$appName';
    Directory(folder).createSync(recursive: true);
    session = File('${dir.path}/session.json');
    engine = FakeEngine();
  });
  tearDown(() => dir.deleteSync(recursive: true));

  test('a new document is saved under its name in the app\'s folder', () {
    expect(autosavePath(folder: folder, path: null, title: 'Untitled', ext: 'numbers'), '$folder/Untitled.numbers');
    File('$folder/Untitled.numbers').writeAsStringSync('x');
    expect(autosavePath(folder: folder, path: null, title: 'Untitled', ext: 'numbers'), '$folder/Untitled 2.numbers');
    // a title that can't be a file's name
    expect(autosavePath(folder: folder, path: null, title: 'A/B: C', ext: 'numbers'), '$folder/A B  C.numbers');
    expect(autosavePath(folder: folder, path: null, title: '', ext: 'numbers'), '$folder/Untitled 2.numbers');
    // a dot in a title isn't an extension
    expect(autosavePath(folder: folder, path: null, title: 'Mr. Smith', ext: 'numbers'), '$folder/Mr. Smith.numbers');
  });

  test('a document in the app\'s folder, or handed over by another app, is saved where it is', () {
    expect(autosavePath(folder: folder, path: '$folder/Report.xlsx', title: 'Report.xlsx', ext: 'numbers'), '$folder/Report.xlsx');
    final copy = '${dir.path}/cache/incoming/1/Report.xlsx';
    expect(autosavePath(folder: folder, path: copy, title: 'Report.xlsx', ext: 'numbers', handedOver: true), copy);
    // one opened from elsewhere (the system's picker): a copy in the app's folder, in its own format
    expect(autosavePath(folder: folder, path: copy, title: 'Report.xlsx', ext: 'numbers'), '$folder/Report.xlsx');
    // one in a format the app only reads: saved as the app's own
    expect(autosavePath(folder: folder, path: '$folder/Old.zzz', title: 'Old.zzz', ext: 'numbers'), '$folder/Old.numbers');
  });

  testWidgets('what\'s typed is saved a moment after the last change', (tester) async {
    final a = saver()..start();
    a.changed();
    await tester.pump(const Duration(seconds: 5));
    expect(engine.saves, 0, reason: 'nothing changed: nothing saved');
    expect(Directory(folder).listSync(), isEmpty);

    engine.type();
    a.changed();
    await tester.pump(const Duration(seconds: 2));
    engine.type();
    a.changed();
    await tester.pump(const Duration(seconds: 2));
    expect(engine.saves, 0, reason: 'still typing');
    await tester.pump(const Duration(seconds: 2));
    expect(engine.saves, 1);
    expect(File('$folder/Untitled.numbers').existsSync(), isTrue);
    expect(engine.status['path'], '$folder/Untitled.numbers');

    // typed more: saved where it is now, not as another file
    engine.type();
    a.changed();
    await tester.pump(const Duration(seconds: 4));
    expect(engine.saves, 2);
    expect(Directory(folder).listSync().length, 1);
    a.dispose();
  });

  testWidgets('leaving the app saves at once and writes down what was open and where', (tester) async {
    String? saved;
    final a = AutoSaver(folder: folder, session: session, ext: 'numbers', status: () => engine.status, save: engine.save, place: () => {'x': 12.0, 'y': 340.5, 'zoom': 1.5}, onSaved: (p) => saved = p)
      ..ready = true
      ..start();
    engine.type();
    a.changed();
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    expect(engine.saves, 1, reason: 'saved once, straight away');
    expect(saved, '$folder/Untitled.numbers');
    final j = jsonDecode(session.readAsStringSync()) as Map<String, dynamic>;
    expect(j['path'], '$folder/Untitled.numbers');
    expect(j['place'], {'x': 12.0, 'y': 340.5, 'zoom': 1.5});
    // (the pending save doesn't run again)
    await tester.pump(const Duration(seconds: 5));
    expect(engine.saves, 1);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    a.dispose();

    // the next start (Android had closed the app): that document, at that place
    final last = Session.take(session);
    expect(last?.path, '$folder/Untitled.numbers');
    expect(last?.place['y'], 340.5);
    expect(last?.from, isNull);
  });

  testWidgets('a new document nothing was typed in leaves nothing behind', (tester) async {
    final a = saver()..start();
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    expect(engine.saves, 0);
    expect(Directory(folder).listSync(), isEmpty);
    expect(session.existsSync(), isFalse);
    expect(Session.take(session), isNull);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    a.dispose();
  });

  testWidgets('something being typed that isn\'t entered yet is left alone, and saved on leaving', (tester) async {
    var typing = true;
    final a = saver(typing: () => typing)..start();
    engine.type();
    a.changed();
    await tester.pump(const Duration(seconds: 10));
    expect(engine.saves, 0, reason: 'saving would enter it');
    // entered: that change saves it
    typing = false;
    a.changed();
    await tester.pump(const Duration(seconds: 4));
    expect(engine.saves, 1);
    // typed in again, nothing entered yet (the document itself unchanged), and the app is left
    typing = true;
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    expect(engine.saves, 2);
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    a.dispose();
  });

  test('a document from another app is remembered with where it came from', () {
    final copy = '${dir.path}/Report.xlsx';
    File(copy).writeAsStringSync('x');
    final inc = Incoming(path: copy, name: 'Report.xlsx', uri: 'content://files/7', writable: true);
    engine.status = {'title': 'Report.xlsx', 'edited': true, 'path': copy};
    saver(from: (p) => p == copy ? inc : null).flush();
    expect(engine.status['path'], copy, reason: 'saved to the copy it was opened from');
    final last = Session.take(session);
    expect(last?.from?.uri, 'content://files/7');
    expect(last?.from?.writable, isTrue);
    expect(last?.from?.path, copy);
  });

  test('nothing is forgotten before the last session is open again', () {
    engine.status = {'title': 'A.numbers', 'edited': false, 'path': '$folder/A.numbers'};
    File('$folder/A.numbers').writeAsStringSync('x');
    saver().flush();
    expect(Session.take(session)?.path, '$folder/A.numbers');
    // the app is left while that's still opening (the engine has a blank document meanwhile)
    engine.status = {'title': 'Untitled', 'edited': false, 'path': null};
    final a = saver()..ready = false;
    a.flush();
    expect(session.existsSync(), isTrue);
    // open again: written afresh
    engine.status = {'title': 'A.numbers', 'edited': false, 'path': '$folder/A.numbers'};
    a.ready = true;
    a.remember();
    expect(Session.take(session)?.path, '$folder/A.numbers');
  });

  test('a session whose document is gone, or that the app died opening, isn\'t tried again', () {
    engine.status = {'title': 'A.numbers', 'edited': false, 'path': '$folder/A.numbers'};
    File('$folder/A.numbers').writeAsStringSync('x');
    saver().flush();
    expect(Session.take(session), isNotNull);
    // (taken, and never opened: the app died there)
    expect(Session.take(session), isNull);
    expect(session.existsSync(), isFalse);

    saver().flush();
    File('$folder/A.numbers').deleteSync();
    expect(Session.take(session), isNull);

    session.writeAsStringSync('{"path": ');
    expect(Session.take(session), isNull);
  });

  test('a document saved as a package (a folder) is saved and opened again like any other', () {
    final pkg = '$folder/Deck.numbers';
    Directory(pkg).createSync();
    engine.status = {'title': 'Deck', 'edited': true, 'path': pkg};
    final a = AutoSaver(folder: folder, session: session, ext: 'numbers', status: () => engine.status, save: (p) => engine.status = {...engine.status, 'edited': false})..ready = true;
    expect(a.saveNow(), pkg);
    a.remember();
    expect(Session.take(session)?.path, pkg);
  });

  test('a save that fails keeps the document as changed, and no session points at a missing file', () {
    engine.fails = true;
    engine.type();
    final a = saver();
    expect(a.saveNow(), isNull);
    a.remember();
    expect(engine.status['edited'], isTrue);
    expect(session.existsSync(), isFalse);
  });
}
