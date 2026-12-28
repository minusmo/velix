//! Moving between functions and classes.

crate::cases! {
    in "main.rs";
    next_function ["normal:]f"] "|fn a() {}\nstruct S;\nfn b() {}\n", "]f" => "fn a() {}\nstruct S;\n|fn b() {}\n";
    previous_function ["normal:[f"] "fn a() {}\nstruct S;\nfn |b() {}\n", "[f[f" => "|fn a() {}\nstruct S;\nfn b() {}\n";
    next_class ["normal:]c"] "|fn a() {}\nstruct S;\nfn b() {}\n", "]c" => "fn a() {}\n|struct S;\nfn b() {}\n";
    previous_class ["normal:[c"] "enum E {}\nfn a() {}\n|struct S;\n", "[c" => "|enum E {}\nfn a() {}\nstruct S;\n";

    delete_to_the_next_function ["operator:]f"] "|const A: u8 = 1; fn a() {}\n", "d]f" => "|fn a() {}\n";
    delete_to_the_previous_function ["operator:[f"] "fn a() {} |const A: u8 = 1;\n", "d[f" => "|const A: u8 = 1;\n";
    delete_to_the_next_class ["operator:]c"] "|fn a() {} struct S;\n", "d]c" => "|struct S;\n";
    delete_to_the_previous_class ["operator:[c"] "struct S; |fn a() {}\n", "d[c" => "|fn a() {}\n";

    delete_inside_a_function ["operator:if"] "fn a() { le|t x = 1; }\nfn b() {}\n", "dif" => "fn a() {|}\nfn b() {}\n";
    delete_around_a_function ["operator:af"] "struct S;\nfn a() { le|t x = 1; }\nfn b() {}\n", "daf" => "struct S;\n|\nfn b() {}\n";
    change_inside_a_struct ["operator:ic"] "struct S { a|: u8 }\n", "cic x: i8 <Esc>" => "struct S { x: i8| }\n";
    delete_around_a_struct ["operator:ac"] "fn a() {}\nstruct S { a|: u8 }\n", "dac" => "fn a() {}\n|\n";
    change_inside_an_argument ["operator:ia"] "fn a(x|: u8, y: u8) {}\n", "ciaz: i8<Esc>" => "fn a(z: i|8, y: u8) {}\n";
    delete_around_an_argument ["operator:aa"] "fn a(x|: u8) {}\n", "daa" => "fn a(|) {}\n";
    delete_inside_a_comment ["operator:im"] "fn a() {} // no|te\n", "dim" => "fn a() {}| \n";
    delete_around_a_comment ["operator:am"] "fn a() {} /* no|te */\n", "dam" => "fn a() {}| \n";

    select_inside_a_function ["visual:if"] "fn a() { le|t x; }\n", "vif" => "fn a() {« let x; |»}\n";
    select_around_a_function ["visual:af"] "fn a() { le|t x; }\nfn b() {}\n", "vaf" => "«fn a() { let x; }|»\nfn b() {}\n";
    select_inside_a_struct ["visual:ic"] "struct S { a|: u8 }\n", "vic" => "struct S {« a: u8 |»}\n";
    select_around_a_struct ["visual:ac"] "struct S { a|: u8 }\n", "vac" => "«struct S { a: u8 }|»\n";
    select_inside_an_argument ["visual:ia"] "fn a(x|: u8, y: u8) {}\n", "via" => "fn a(«x: u8|», y: u8) {}\n";
    select_around_an_argument ["visual:aa"] "fn a(x: u8, y|: u8) {}\n", "vaa" => "fn a(x: u8, «y: u8|») {}\n";
    select_inside_a_comment ["visual:im"] "fn a() {} // no|te", "vim" => "fn a() {} «// note|»";
    select_around_a_comment ["visual:am"] "fn a() {} // no|te", "vam" => "fn a() {} «// note|»";

    select_to_the_next_function ["visual:]f"] "|use a; fn b() {}\n", "v]f" => "«use a; f|»n b() {}\n";
    select_to_the_previous_function ["visual:[f"] "fn b() {} u|se a;\n", "v[f" => "«|fn b() {} us»e a;\n";
    select_to_the_next_class ["visual:]c"] "|use a; struct S;\n", "v]c" => "«use a; s|»truct S;\n";
    select_to_the_previous_class ["visual:[c"] "struct S; u|se a;\n", "v[c" => "«|struct S; us»e a;\n";
}
