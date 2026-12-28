//! Operators with every motion and text object.

use crate::harness::Editor;
use velix_vim::Mode;

crate::cases! {
    in "a.txt";
    // Every operator, on a motion, on a text object and doubled.
    d_deletes ["normal:d"] "one |two three", "dw" => "one |three";
    c_changes ["normal:c"] "one |two three", "cwTWO<Esc>" => "one TW|O three";
    y_yanks ["normal:y"] "one |two three", "yw$p" => "one two threetwo| ";
    indent_shifts_right ["normal:>"] "|a\nb\nc\n", ">j" => "    |a\n    b\nc\n";
    dedent_shifts_left ["normal:<lt>"] "        |a\n  b\nc\n", "<lt>j" => "    |a\nb\nc\n";
    gu_lowercases ["normal:gu"] "|ONE TWO", "guw" => "|one TWO";
    big_gu_uppercases ["normal:gU"] "|one two", "gUw" => "|ONE two";
    g_tilde_toggles_case ["normal:g~"] "|One tWO", "g~w" => "|oNE tWO";

    dd_deletes_the_line ["operator:d"] "a\n|b\nc\n", "dd" => "a\n|c\n";
    dd_with_a_count_deletes_lines ["operator:d", "normal:{count}"] "|a\nb\nc\n", "2dd" => "|c\n";
    dd_on_the_last_line_moves_up ["operator:d"] "a\n|b\n", "dd" => "|a\n";
    cc_changes_the_line ["operator:c"] "a\n|b b\nc\n", "ccx<Esc>" => "a\n|x\nc\n";
    yy_yanks_the_line ["operator:y"] "|a\nb\n", "yyjp" => "a\nb\n|a\n";
    double_indent_shifts_the_line ["operator:>"] "a\n|b\n", ">>" => "a\n    |b\n";
    double_dedent_shifts_the_line ["operator:<lt>"] "a\n      |b\n", "<lt><lt>" => "a\n  |b\n";
    change_down_leaves_a_line_to_type_on ["operator:j"] "a\n|b\nc\nd\n", "cjx<Esc>" => "a\n|x\nd\n";
    change_to_the_last_line_leaves_a_line_to_type_on ["operator:G"] "a\n|b\nc\n", "cGx<Esc>" => "a\n|x\n";
    change_a_paragraph_leaves_a_line_to_type_on ["operator:ip"] "a\n\n|b\nc\n\nd\n", "cipx<Esc>" => "a\n\n|x\n\nd\n";
    yy_keeps_the_cursor_column ["operator:y"] "a|b\n", "yy" => "a|b\n";
    yank_down_keeps_the_cursor ["operator:j"] "a|b\nc\n", "yj" => "a|b\nc\n";
    dd_goes_to_the_first_non_blank ["operator:d"] "|a\n  b\n", "dd" => "  |b\n";
    escape_gives_up_on_an_operator ["operator:<Esc>"] "|one two", "d<Esc>w" => "one |two";

    delete_left ["operator:h"] "ab|c", "dh" => "a|c";
    delete_left_arrow ["operator:<Left>"] "ab|c", "d<Left>" => "a|c";
    delete_right ["operator:l"] "a|bc", "dl" => "a|c";
    delete_right_arrow ["operator:<Right>"] "a|bc", "d<Right>" => "a|c";
    delete_right_at_the_line_end ["operator:l"] "ab|c\nd", "dl" => "a|b\nd";
    delete_down ["operator:j"] "a|a\nbb\ncc\n", "dj" => "|cc\n";
    delete_down_arrow ["operator:<Down>"] "a|a\nbb\ncc\n", "d<Down>" => "|cc\n";
    delete_up ["operator:k"] "aa\nbb\nc|c\n", "dk" => "|aa\n";
    delete_up_arrow ["operator:<Up>"] "aa\nbb\nc|c\n", "d<Up>" => "|aa\n";
    delete_to_the_next_word ["operator:w"] "|foo.bar baz", "dw" => "|.bar baz";
    delete_the_last_word_of_a_line ["operator:w"] "one |two\nthree", "dw" => "one| \nthree";
    delete_to_the_next_big_word ["operator:W"] "|foo.bar baz", "dW" => "|baz";
    change_word_keeps_the_space ["operator:w"] "|foo bar", "cwx<Esc>" => "|x bar";
    change_big_word_keeps_the_space ["operator:W"] "|foo.a bar", "cWx<Esc>" => "|x bar";
    delete_back_a_word ["operator:b"] "foo.ba|r", "db" => "foo.|r";
    delete_back_a_big_word ["operator:B"] "a foo.ba|r", "dB" => "a |r";
    delete_to_the_word_end ["operator:e"] "|foo.bar baz", "de" => "|.bar baz";
    delete_to_the_big_word_end ["operator:E"] "|foo.bar baz", "dE" => "| baz";
    delete_back_to_a_word_end ["operator:ge"] "foo b|ar", "dge" => "fo|r";
    delete_back_to_a_big_word_end ["operator:gE"] "x a.b c|d", "dgE" => "x a|.";
    delete_to_the_line_start ["operator:0"] "  ab|c", "d0" => "|c";
    delete_to_the_line_start_with_home ["operator:<Home>"] "  ab|c", "d<Home>" => "|c";
    delete_to_the_first_non_blank ["operator:^"] "  ab|c", "d^" => "  |c";
    delete_to_the_line_end ["operator:$"] "a|bc\nd", "d$" => "|a\nd";
    delete_to_the_line_end_with_end ["operator:<End>"] "a|bc\nd", "d<End>" => "|a\nd";
    delete_to_the_first_line ["operator:gg"] "a\nb|b\nc\n", "dgg" => "|c\n";
    delete_to_the_last_line ["operator:G"] "a\nb|b\nc\n", "dG" => "|a\n";
    delete_to_a_line ["operator:G"] "a\n|b\nc\nd\n", "d3G" => "a\n|d\n";
    delete_to_the_matching_bracket ["operator:%"] "f|(a(b))c", "d%" => "f|c";
    delete_back_to_the_matching_bracket ["operator:%"] "f(a(b)|)c", "d%" => "f|c";
    delete_to_the_paragraph_end ["operator:}"] "|a\nb\n\nc\n", "d}" => "|\nc\n";
    delete_to_the_paragraph_end_from_mid_line ["operator:}"] "a|a\nb\n\nc\n", "d}" => "|a\n\nc\n";
    delete_to_the_paragraph_start ["operator:{"] "a\n\nb\n|c\n", "d{" => "a\n|c\n";
    delete_to_a_character ["operator:f{char}"] "|a,b,c", "df," => "|b,c";
    delete_back_to_a_character ["operator:F{char}"] "a,b,|c", "dF," => "a,b|c";
    delete_till_a_character ["operator:t{char}"] "|ab,c", "dt," => "|,c";
    delete_till_the_next_character ["operator:t{char}"] "|a,b", "dt," => "|,b";
    delete_back_till_a_character ["operator:T{char}"] "a,bc|d", "dT," => "a,|d";
    delete_with_a_repeated_find ["operator:;"] "|a,b,c", "f,d;" => "a|c";
    delete_with_a_reversed_find ["operator:,"] "a,b|,c", "f,F,d," => "a|c";
    delete_lines_to_a_mark ["operator:'{mark}"] "a|a\nb\nc\nd\n", "majjd'a" => "|d\n";
    delete_to_an_exact_mark ["operator:`{mark}"] "a|bcd", "ma$d`a" => "a|d";
    delete_with_a_count_after_the_operator ["operator:{count}"] "|a b c d", "d2w" => "|c d";
    counts_before_and_after_the_operator_multiply ["normal:{count}", "operator:{count}"] "|a b c d e", "2d2w" => "|e";

    delete_to_a_match ["operator:/", "search:<CR>"] "|one two\nx two\n", "d/two<CR>" => "|two\nx two\n";
    delete_back_to_a_match ["operator:?"] "one two |three\n", "d?two<CR>" => "one |three\n";
    change_to_a_match ["operator:/"] "|one two\nx two\n", "c/two<CR>X<Esc>" => "|Xtwo\nx two\n";
    yank_to_a_match_keeps_the_cursor ["operator:/"] "|one two\n", "y/two<CR>P" => "one| one two\n";
    yank_back_to_a_match_moves_the_cursor ["operator:?"] "one two |three\n", "y?two<CR>P" => "one two| two three\n";
    uppercase_to_a_match ["operator:/"] "|one two three\n", "gU/three<CR>" => "|ONE TWO three\n";
    indent_to_a_match ["operator:/"] "|a\nb x\nc\n", ">/x<CR>" => "    |a\n    b x\nc\n";
    delete_to_a_match_into_a_register ["operator:/"] "|one two\n", "\"ad/two<CR>\"ap" => "tone| wo\n";
    delete_to_a_match_at_a_line_start_keeps_the_line_break ["operator:/"] "a |b\nc d\n", "d/c<CR>" => "a| \nc d\n";
    delete_whole_lines_to_a_match ["operator:/"] "  |a b\nc d\n", "d/c<CR>" => "|c d\n";
    delete_over_a_line_break_to_a_match ["operator:/"] "a |b\nc d\n", "d/d<CR>" => "a |d\n";
    delete_to_a_match_wraps_around ["operator:/"] "one |two\n", "d/one<CR>" => "|two\n";
    delete_nothing_to_the_match_under_the_cursor ["operator:/"] "|one two\n", "d/one<CR>" => "|one two\n";
    delete_to_the_second_match ["operator:/", "operator:{count}"] "|a x b x c\n", "d2/x<CR>" => "|x c\n";
    counts_around_the_operator_multiply_for_a_match ["operator:/", "normal:{count}"] "|x x x x x x\n", "2d2/x<CR>" => "|x x\n";
    delete_to_the_next_match ["operator:n"] "|a x b x c x d\n", "/x<CR>dn" => "a |x c x d\n";
    delete_to_the_previous_match ["operator:N"] "|a x b x c x d\n", "/x<CR>ndN" => "a |x c x d\n";
    delete_in_the_direction_of_the_search ["operator:n"] "a x b x c |x d\n", "?x<CR>dn" => "a |x c x d\n";
    delete_to_the_second_next_match ["operator:n"] "|a x b x c x d\n", "/x<CR>d2n" => "a |x d\n";
    delete_to_a_match_is_repeated ["operator:/", "normal:."] "|a x b x c x d\n", "d/x<CR>." => "|x c x d\n";
    delete_to_a_match_is_repeated_with_a_count ["operator:/", "normal:."] "|a x b x c x d\n", "d/x<CR>2." => "|x d\n";
    change_to_a_match_is_repeated ["operator:/", "normal:."] "|a x b x c\n", "c/x<CR>N<Esc>w." => "Nx |Nx c\n";
    delete_to_a_match_is_one_undo_step ["operator:/", "normal:u"] "|a x b x c\n", "d/x<CR>u" => "|a x b x c\n";
    delete_to_a_match_in_a_macro ["operator:/", "normal:@{reg}"] "|a x b x c x d\n", "qad/x<CR>q@a" => "|x c x d\n";
    delete_to_a_match_from_every_cursor ["operator:/"] "|one two\n|six two\n", "d/two<CR>" => "|two\n|two\n";
    uppercase_from_two_cursors_to_the_same_match ["operator:/"] "|one |two x\n", "gU/x<CR>" => "|ONE |TWO x\n";
    uppercase_from_two_cursors_to_the_same_line_end ["operator:$"] "|one |two\n", "gU$" => "|ONE |TWO\n";
    escape_in_the_search_gives_up_the_operator ["operator:/", "search:<Esc>"] "|one two\n", "d/two<Esc>x" => "|ne two\n";
    backspace_out_of_the_search_gives_up_the_operator ["operator:/", "search:<BS>"] "|one two\n", "d/t<BS><BS>w" => "one |two\n";
    an_empty_search_gives_up_the_operator ["operator:/", "search:<CR>"] "|one two\n", "d/<CR>w" => "one |two\n";
    next_match_without_a_search_gives_up_the_operator ["operator:n"] "|one two\n", "dnw" => "one |two\n";

    equals_takes_its_motion_and_does_nothing ["normal:=", "operator:j"] "|b\n  a\n", "=j" => "|b\n  a\n";
    equals_takes_its_text_object_and_does_nothing ["normal:=", "operator:ip"] "|b\n  a\n", "=ip" => "|b\n  a\n";
    double_equals_does_nothing ["operator:="] "|b\n  a\n", "==" => "|b\n  a\n";
    equals_takes_its_search_and_does_nothing ["normal:=", "operator:/"] "|b\n  a\n", "=/a<CR>" => "|b\n  a\n";
    an_unsupported_operator_is_not_repeated ["normal:=", "normal:gc", "normal:."] "|abc\n", "x==gcc." => "|c\n";
    a_motion_after_an_unsupported_operator_moves ["normal:gc", "normal:w"] "|one two\n", "gccw" => "one |two\n";
    a_shell_filter_takes_its_command ["normal:!", "operator:ip", "command:<CR>"] "|b\na\n", "!ipsort<CR>" => "|b\na\n";
    a_shell_filter_can_be_given_up ["operator:!", "command:<Esc>"] "|b c\n", "!!so<Esc>w" => "b |c\n";

    delete_inside_a_word ["operator:iw"] "foo.b|ar baz", "diw" => "foo.| baz";
    delete_around_a_word ["operator:aw"] "one t|wo three", "daw" => "one |three";
    delete_around_the_last_word ["operator:aw"] "one t|wo", "daw" => "on|e";
    delete_inside_a_big_word ["operator:iW"] "foo.b|ar baz", "diW" => "| baz";
    delete_around_a_big_word ["operator:aW"] "foo.b|ar baz", "daW" => "|baz";
    delete_inside_a_paragraph ["operator:ip"] "a\n\nb\n|c\n\nd\n", "dip" => "a\n\n|\nd\n";
    delete_around_a_paragraph ["operator:ap"] "a\n\nb\n|c\n\nd\n", "dap" => "a\n\n|d\n";
    delete_inside_parentheses ["operator:i("] "f(a, |b)", "di(" => "f(|)";
    delete_inside_parentheses_from_the_closing_name ["operator:i)"] "f(a, |b)", "di)" => "f(|)";
    delete_inside_parentheses_with_b ["operator:ib"] "f(a, |b)", "dib" => "f(|)";
    delete_around_parentheses ["operator:a("] "f(a, |b) c", "da(" => "f| c";
    delete_around_parentheses_from_the_closing_name ["operator:a)"] "f(a, |b) c", "da)" => "f| c";
    delete_around_parentheses_with_b ["operator:ab"] "f(a, |b) c", "dab" => "f| c";
    delete_inside_braces ["operator:i{"] "f{a, |b}", "di{" => "f{|}";
    delete_inside_braces_from_the_closing_name ["operator:i}"] "f{a, |b}", "di}" => "f{|}";
    delete_inside_braces_with_big_b ["operator:iB"] "f{a, |b}", "diB" => "f{|}";
    delete_around_braces ["operator:a{"] "f{a, |b} c", "da{" => "f| c";
    delete_around_braces_from_the_closing_name ["operator:a}"] "f{a, |b} c", "da}" => "f| c";
    delete_around_braces_with_big_b ["operator:aB"] "f{a, |b} c", "daB" => "f| c";
    delete_inside_brackets ["operator:i["] "f[a, |b]", "di[" => "f[|]";
    delete_inside_brackets_from_the_closing_name ["operator:i]"] "f[a, |b]", "di]" => "f[|]";
    delete_around_brackets ["operator:a["] "f[a, |b] c", "da[" => "f| c";
    delete_around_brackets_from_the_closing_name ["operator:a]"] "f[a, |b] c", "da]" => "f| c";
    delete_inside_angle_brackets ["operator:i<lt>"] "V<a, |b>", "di<lt>" => "V<|>";
    delete_inside_angle_brackets_from_the_closing_name ["operator:i>"] "V<a, |b>", "di>" => "V<|>";
    delete_around_angle_brackets ["operator:a<lt>"] "V<a, |b> c", "da<lt>" => "V| c";
    delete_around_angle_brackets_from_the_closing_name ["operator:a>"] "V<a, |b> c", "da>" => "V| c";
    delete_inside_double_quotes ["operator:i\""] "x = \"a |b\";", "di\"" => "x = \"|\";";
    delete_around_double_quotes ["operator:a\""] "x=\"a |b\";", "da\"" => "x=|;";
    delete_inside_single_quotes ["operator:i'"] "x = 'a |b';", "di'" => "x = '|';";
    delete_around_single_quotes ["operator:a'"] "x='a |b';", "da'" => "x=|;";
    delete_inside_backticks ["operator:i`"] "x = `a |b`;", "di`" => "x = `|`;";
    delete_around_backticks ["operator:a`"] "x=`a |b`;", "da`" => "x=|;";
    a_quote_object_reaches_forward_to_the_next_string ["operator:i\""] "|x = \"a\"", "ci\"b<Esc>" => "x = \"|b\"";
    a_key_that_is_no_motion_cancels_the_operator ["normal:d", "normal:x"] "|abcd", "dzxdxx" => "|cd";
    a_modified_key_cancels_the_operator ["normal:d"] "|abcd\n", "d<C-n>x" => "|bcd\n";
    an_operator_reaches_only_the_innermost_pair ["operator:i("] "f(a, g(|b), c)", "di(" => "f(a, g(|), c)";

    delete_inside_spaces ["operator:iw"] "a |  b\n", "diw" => "a|b\n";
    delete_around_a_word_on_spaces ["operator:aw"] "a |  b c\n", "daw" => "a| c\n";
    delete_around_the_last_big_word ["operator:aW"] "a |b.c\n", "daW" => "|a\n";
    delete_inside_outer_parentheses ["operator:i("] "f(a, (b), |c)\n", "di(" => "f(|)\n";
    delete_from_the_closing_parenthesis ["operator:i("] "f(a, (b), c|)\n", "di(" => "f(|)\n";
    delete_from_the_opening_parenthesis ["operator:a("] "f|(a, (b), c) d\n", "da(" => "f| d\n";
    delete_inside_braces_over_lines ["operator:i{"] "f {\n  |a\n  b\n}\n", "di{" => "f {\n|}\n";
    delete_around_braces_over_lines ["operator:a{"] "f {\n  |a\n} g\n", "da{" => "f | g\n";
    delete_nothing_outside_of_parentheses ["operator:i("] "a |b (c)\n", "di(" => "a b (|)\n";
    delete_inside_quotes_with_an_escaped_quote ["operator:i\""] "x = \"a \\\" |b\" c\n", "di\"" => "x = \"|\" c\n";
    delete_around_quotes_takes_the_space ["operator:a\""] "x = \"|a\" c\n", "da\"" => "x = |c\n";
    delete_nothing_without_quotes ["operator:i\""] "a |b c\n", "di\"" => "a |b c\n";
    delete_inside_blank_lines ["operator:ip"] "a\n|\n\nb\n", "dip" => "a\n|b\n";
    delete_around_the_last_paragraph ["operator:ap"] "a\n\n|b\nc\n", "dap" => "|a\n";
    delete_around_blank_lines ["operator:ap"] "a\n\n|\nb\nc\n\nd\n", "dap" => "a\n|\nd\n";
    delete_several_words_over_lines ["operator:w"] "a |b\nc d\n", "d2w" => "a |d\n";
    delete_backward_over_the_line_break ["operator:b"] "ab\n|cd\n", "db" => "|cd\n";
    delete_to_the_last_word_end ["operator:e"] "|ab cd\n", "d2e" => "|\n";
    delete_nothing_below_the_last_line ["operator:j"] "a\n|b\n", "dj" => "a\n|b\n";
    delete_nothing_above_the_first_line ["operator:k"] "|a\nb\n", "dk" => "|a\nb\n";
    delete_nothing_left_of_the_line_start ["operator:h"] "a\n|b\n", "dh" => "a\n|b\n";
    delete_the_last_character ["operator:l"] "a|b\nc\n", "dl" => "|a\nc\n";
    delete_to_a_bracket_back ["operator:%"] "f(a, b|) c\n", "d%" => "f| c\n";
    change_a_word_keeps_the_space ["operator:w"] "|ab  cd\n", "cwx<Esc>" => "|x  cd\n";
    change_on_a_space_changes_one_space ["operator:w"] "a|  b\n", "cwx<Esc>" => "a|xb\n";
    change_two_words ["operator:w"] "|ab cd ef\n", "c2wx<Esc>" => "|x ef\n";
    change_the_last_line ["operator:c"] "a\n  |b\n", "ccx<Esc>" => "a\n  |x\n";
    change_lines_with_a_count ["operator:c"] "|a\nb\nc\n", "2ccx<Esc>" => "|x\nc\n";
    delete_lines_with_a_count ["operator:d", "operator:{count}"] "|a\nb\nc\nd\n", "d3d" => "|d\n";
    dedent_takes_what_is_there ["operator:<lt>"] "  |a\n", "<lt><lt>" => "|a\n";
    indent_leaves_empty_lines ["operator:j"] "|a\n\nb\n", ">2j" => "    |a\n\n    b\n";
    uppercase_a_word_with_other_letters ["operator:w"] "|äöü ß\n", "gUw" => "|ÄÖÜ ß\n";
    uppercase_back ["operator:b"] "ab c|d\n", "gUb" => "ab |Cd\n";
    yank_backward_moves_to_the_start ["operator:b"] "ab c|d\n", "yb" => "ab |cd\n";
    delete_a_find_backward ["operator:F{char}"] "a,b,|c\n", "d2F," => "a|c\n";
    repeat_a_find_after_an_operator ["operator:;"] "|a,b,c,d\n", "f,d;" => "a|c,d\n";
    change_word_on_its_last_character ["operator:w"] "a|b cd\n", "cwx<Esc>" => "a|x cd\n";
    change_two_words_from_the_end_of_the_first ["operator:w"] "a|b cd ef\n", "c2wx<Esc>" => "a|x ef\n";
    change_the_last_word_of_a_line ["operator:w"] "a |bc\nd\n", "cwx<Esc>" => "a |x\nd\n";
    change_two_words_on_spaces ["operator:w"] "a|  b c\n", "c2wx<Esc>" => "a|xc\n";
    change_to_the_word_end_on_its_last_character ["operator:e"] "a|b cd\n", "cex<Esc>" => "a|x\n";
    delete_around_a_word_keeps_the_indentation ["operator:aw"] "  |b\nc\n", "daw" => " | \nc\n";
    delete_around_a_word_on_trailing_spaces ["operator:aw"] "a| \nb c\n", "daw" => "a| c\n";
    delete_around_a_word_before_a_dot ["operator:aw"] "a |b.\n", "daw" => "a|.\n";
    delete_around_the_last_blank_lines_does_nothing ["operator:ap"] "a\n|\n\n", "dap" => "a\n|\n\n";
    delete_around_quotes_takes_the_space_before ["operator:a\""] "x = \"|a\"\n", "da\"" => "x |=\n";
    delete_around_quotes_before_a_comma ["operator:a\""] "f( \"|a\", b)\n", "da\"" => "f(|, b)\n";
    change_inside_braces_over_lines ["operator:i{"] "f {\n  |a\n  b\n}\n", "ci{x<Esc>" => "f {\n  |x\n}\n";
    yank_inside_braces_over_lines ["operator:i{"] "f {\n  |a\n  b\n}\n", "yi{P" => "f {\n  |a\n  b\n  a\n  b\n}\n";
    delete_inside_indented_braces ["operator:i{"] "  f {\n    |a\n  }\n", "di{" => "  f {\n  |}\n";
    delete_inside_braces_with_text_after_the_first ["operator:i{"] "f { |a\n  b\n}\n", "di{" => "f |{\n}\n";
    delete_inside_empty_braces ["operator:i{"] "f |{\n}\n", "di{" => "f {\n|}\n";
    change_inside_empty_braces ["operator:i{"] "f |{\n}\n", "ci{x<Esc>" => "f {\n|x}\n";
    yank_inside_braces_goes_to_the_first_line ["operator:i{"] "f {\n  a\n  |b\n}\n", "yi{" => "f {\n|  a\n  b\n}\n";
    uppercase_inside_braces ["operator:i{"] "f {\n  a\n  |b\n}\n", "gUi{" => "f {\n|  A\n  B\n}\n";
    indent_inside_braces ["operator:i{"] "f {\na\n|b\n}\n", ">i{" => "f {\n    |a\n    b\n}\n";
    delete_inside_parentheses_over_lines ["operator:i("] "f(\n  |a,\n  b\n)\n", "di(" => "f(\n|)\n";
    delete_to_the_end_of_the_next_line ["operator:$"] "a|b\ncd\nef\n", "d2$" => "|a\nef\n";
    cc_keeps_the_indentation ["operator:c"] "  a\n    |b\n", "ccx<Esc>" => "  a\n    |x\n";
    change_down_keeps_the_indentation ["operator:j"] "    |b\n  c\nd\n", "cjx<Esc>" => "    |x\nd\n";
    change_a_paragraph_keeps_the_indentation ["operator:ip"] "    |b\n  c\n\nd\n", "cipx<Esc>" => "    |x\n\nd\n";
    delete_two_words_with_an_empty_line ["operator:w"] "|a\n\nb\n", "d2w" => "|b\n";
    delete_words_over_an_empty_line ["operator:w"] "|a\n\nb c\n", "d3w" => "|c\n";
    delete_word_on_an_empty_line ["operator:w"] "|\n\nb\n", "dw" => "|\nb\n";
    delete_back_to_an_empty_line ["operator:b"] "a\n\n|b\n", "db" => "a\n|b\n";
    change_inside_a_word_on_an_empty_line ["operator:iw"] "a\n|\nb\n", "ciwx<Esc>" => "a\n|x\nb\n";
    delete_inside_a_word_on_an_empty_line ["operator:iw"] "a\n|\nb\n", "diw" => "a\n|\nb\n";
    change_right_on_an_empty_line ["operator:l"] "|\nb\n", "clx<Esc>" => "|x\nb\n";
    delete_inside_the_second_string ["operator:i\""] "f(\"a\", \"|b\", \"c\")\n", "di\"" => "f(\"a\", \"|\", \"c\")\n";
    delete_inside_quotes_from_the_opening_quote ["operator:i\""] "f(\"a\", |\"b\")\n", "di\"" => "f(\"a\", \"|\")\n";
    delete_inside_quotes_from_the_closing_quote ["operator:i\""] "f(\"a\", \"b|\")\n", "di\"" => "f(\"a\", \"|\")\n";
    delete_inside_quotes_only_on_this_line ["operator:i\""] "\"a\"\nb |c \"d\"\n", "di\"" => "\"a\"\nb c \"|\"\n";
    delete_nothing_after_the_last_string ["operator:i\""] "\"a\" |b\n", "di\"" => "\"a\" |b\n";
    delete_nothing_with_a_single_quote_mark ["operator:i'"] "it|'s x\n", "di'" => "it|'s x\n";
    delete_inside_empty_quotes ["operator:i\""] "f(\"|\")\n", "di\"" => "f(\"|\")\n";
    change_inside_empty_quotes ["operator:i\""] "f(\"|\")\n", "ci\"x<Esc>" => "f(\"|x\")\n";
    delete_around_quotes_with_spaces_on_both_sides ["operator:a\""] "a \"|b\" c\n", "da\"" => "a |c\n";
    delete_inside_the_last_paragraph_without_a_newline ["operator:ip"] "a\n\n|b\nc", "dip" => "a\n|\n";
    delete_around_the_last_paragraph_without_a_newline ["operator:ap"] "a\n\n|b\nc", "dap" => "|a\n";
    delete_around_blank_lines_before_the_last_paragraph ["operator:ap"] "a\n|\nb\nc", "dap" => "|a\n";
    delete_inside_the_last_blank_lines ["operator:ip"] "a\n\n|\n", "dip" => "|a\n";
    delete_words_down_to_other_text_keeps_the_lines_apart ["operator:w"] "  |a\nb c d\n", "d2w" => "  |c d\n";
    delete_lines_down_to_the_line_end ["operator:e"] "  |a\nbc  \nd\n", "de" => "|d\n";
    delete_from_mid_line_to_a_line_end ["operator:e"] "x |a\nbc\nd\n", "de" => "x| \nd\n";
}

crate::scenarios! {
    ["operator:d", "operator:c", "operator:y", "operator:>", "operator:<lt>"]
    fn an_operator_is_only_doubled_by_its_own_key() {
        let operators = ["d", "c", "y", ">", "<lt>", "gu", "gU", "g~", "="];
        for first in operators {
            for second in ["d", "c", "y", ">", "<lt>", "="] {
                if first == second {
                    continue;
                }
                let mut ed = Editor::new("  a|B\nc\n");
                ed.press(&format!("{first}{second}"));
                assert_eq!(ed.state(), "  a|B\nc\n", "after {first}{second}");
                assert_eq!(ed.clipboard.text(), None, "after {first}{second}");
                // The second key does not start an operator of its own either.
                ed.press("l");
                assert_eq!(ed.text(), "  aB\nc\n", "after {first}{second}l");
            }
        }
    }

    ["operator:/", "operator:n"]
    fn a_search_that_finds_nothing_changes_nothing_and_says_so() {
        for (keys, status) in [
            ("d/zzz<CR>", "Pattern not found: zzz"),
            ("c/zzz<CR>", "Pattern not found: zzz"),
            ("/zzz<CR>dn", "Pattern not found: zzz"),
            ("d/(<CR>", "Invalid regex"),
        ] {
            let mut ed = Editor::new("|one two\n");
            ed.press(keys);
            assert_eq!(ed.state(), "|one two\n", "after {keys}");
            assert_eq!(ed.mode(), Mode::Normal, "after {keys}");
            ed.assert_status(status);
            ed.press("w");
            assert_eq!(ed.state(), "one |two\n", "after {keys}w");
        }
    }

    ["operator:/"]
    fn a_search_that_finds_nothing_stops_a_macro() {
        let mut ed = Editor::new("|one x two\n");
        ed.press("qad/x<CR>iN<Esc>q");
        assert_eq!(ed.text(), "Nx two\n");
        ed.press("0cwone<Esc>0@a");
        assert_eq!(ed.state(), "|one two\n");
    }

    [
        "normal:=", "normal:gq", "normal:gw", "normal:gc", "normal:g?", "normal:zf",
        "operator:=", "operator:q", "operator:w", "operator:c", "operator:?",
    ]
    fn an_unsupported_operator_takes_its_motion_and_says_so() {
        for (operator, doubled) in
            [("=", "="), ("gq", "q"), ("gw", "w"), ("gc", "c"), ("g?", "?"), ("zf", "fb")]
        {
            for motion in [doubled, "j", "ip", "G", "/b<CR>"] {
                let mut ed = Editor::new("|a b\nb\n");
                ed.press(&format!("{operator}{motion}"));
                ed.assert_status(&format!("{operator} is not supported yet"));
                assert_eq!(ed.state(), "|a b\nb\n", "after {operator}{motion}");
                assert_eq!(ed.mode(), Mode::Normal, "after {operator}{motion}");
            }
        }
    }

    ["normal:!", "operator:!", "operator:j", "command:{text}", "command:<CR>"]
    fn a_shell_filter_asks_for_its_command_and_refuses_it() {
        for keys in ["!!", "!j", "!ip", "!G", "!/b<CR>"] {
            let mut ed = Editor::new("|a b\nb\n");
            ed.press(keys);
            assert_eq!(ed.mode(), Mode::Command, "after {keys}");
            assert!(ed.command_line().starts_with(":!█"), "{}", ed.command_line());
            ed.press("dd<CR>");
            ed.assert_status("Unknown command: :!dd");
            assert_eq!(ed.state(), "|a b\nb\n", "after {keys}dd<CR>");
            assert_eq!(ed.mode(), Mode::Normal, "after {keys}dd<CR>");
        }
    }
}
