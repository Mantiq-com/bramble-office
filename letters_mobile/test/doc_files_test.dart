// Documents handed over by other apps (doc_files.dart): the names they open under, and where a
// saved copy goes.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:letters/doc_files.dart';

void main() {
  test('documents open under a name the engine reads', () {
    expect(openName('Report.docx', null), 'Report.docx');
    expect(openName('notes.v2.MD', 'text/markdown'), 'notes.v2.MD');
    // a template opens as a document
    expect(openName('Letterhead.dotx', null), 'Letterhead.docx');
    // no extension: from the type
    expect(openName('attachment', 'application/vnd.openxmlformats-officedocument.wordprocessingml.document'), 'attachment.docx');
    expect(openName('Essay', 'application/x-iwork-pages-sffpages; charset=binary'), 'Essay.pages');
    // not one Letters opens
    expect(openName('Old.doc', 'application/msword'), isNull);
    expect(openName('Sheet.xlsx', null), isNull);
  });

  test('only Word and Pages documents are written back', () {
    expect(writable.containsAll({'docx', 'pages'}), isTrue);
    expect(writable.contains('rtf') || writable.contains('txt'), isFalse);
  });

  test('a copy takes a free name in the folder', () {
    final dir = Directory.systemTemp.createTempSync('letters-files');
    expect(freeName(dir.path, 'Report', 'docx'), '${dir.path}/Report.docx');
    File('${dir.path}/Report.docx').writeAsStringSync('x');
    File('${dir.path}/Report 2.docx').writeAsStringSync('x');
    expect(freeName(dir.path, 'Report', 'docx'), '${dir.path}/Report 3.docx');
    expect(inFolder(dir.path, '${dir.path}/Report.docx'), isTrue);
    expect(inFolder(dir.path, '${dir.path}-other/Report.docx'), isFalse);
    expect((extOf('/a.b/Report.Pages'), stemOf('/a.b/Report.Pages')), ('pages', 'Report'));
    dir.deleteSync(recursive: true);
  });
}
