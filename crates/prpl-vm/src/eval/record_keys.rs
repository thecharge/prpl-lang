//! Inspect the record after a fault so a late check cannot pass.
use super::{Control, Value, Vm, VmConfig};
use prpl_syntax::parse;

#[test]
fn guard_before_storing_and_preserve_aliases() {
    let code = "type R = { [k: text]: int | `value`, key_name: `value` }\nlet mut row: R = { key_name: `value`, retries: 3 }\nlet before = row\nlet key: text = `key_name`\nrow[`retries`] = 8\nrow[key] = 9";
    for (source, status) in [
        (code.to_owned(), 2),
        (code.replace("row[key] = 9", "row[key] = `value`"), 0),
    ] {
        let parsed = parse(&source, "record.prpl");
        assert!(parsed.diags.is_empty());
        let config = VmConfig::default();
        let mut vm = Vm::new(&config);
        vm.register_decls(&parsed.program);
        let (last, prefix) = parsed.program.items.split_last().unwrap();
        let init = vm.exec_statements(prefix.iter().filter_map(Vm::entry_statement));
        assert!(matches!(init, Control::Next));
        let result = vm.exec_stmt(Vm::entry_statement(last).unwrap());
        if status == 2 {
            let Control::Fault(fault) = result else {
                panic!()
            };
            assert_eq!(fault.code, "F005");
            assert_eq!(fault.line, 6);
            assert!(fault.message.contains("key_name"));
        } else {
            assert!(matches!(result, Control::Next));
        }
        let globals = &vm.scopes[0];
        let Value::Record(row) = &globals["row"] else {
            panic!()
        };
        let Value::Record(before) = &globals["before"] else {
            panic!()
        };
        assert_eq!(before["retries"], Value::Int(3));
        assert_eq!(row["retries"], Value::Int(8));
        assert_eq!(row["key_name"], Value::Text("value".to_owned()));
    }
}
