// Spreadsheets handed over by other apps (doc_files.dart): the names they open under.
import 'package:flutter_test/flutter_test.dart';
import 'package:values/doc_files.dart';

void main() {
  test('spreadsheets open under a name the engine reads', () {
    expect(openName('Budget.xlsx', null), 'Budget.xlsx');
    expect(openName('data.CSV', 'text/comma-separated-values'), 'data.CSV');
    expect(openName('export', 'text/csv'), 'export.csv');
    expect(openName('Macros', 'application/vnd.ms-excel.sheet.macroEnabled.12'), 'Macros.xlsm');
    expect(openName('Old.xls', 'application/vnd.ms-excel'), isNull);
    expect(writable, {'xlsx', 'numbers'});
  });
}
