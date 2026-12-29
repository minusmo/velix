//! Moving the cursor in Normal mode.

crate::cases! {
    in "a.txt";
    h_moves_left ["normal:h"] "ab|c", "h" => "a|bc";
    left_arrow_moves_left ["normal:<Left>"] "ab|c", "<Left>" => "a|bc";
    h_stops_at_the_line_start ["normal:h"] "a\n|b", "h" => "a\n|b";
    l_moves_right ["normal:l"] "|abc", "l" => "a|bc";
    right_arrow_moves_right ["normal:<Right>"] "|abc", "<Right>" => "a|bc";
    l_stops_at_the_last_character ["normal:l"] "a|b\nc", "l" => "a|b\nc";
    j_moves_down ["normal:j"] "a|b\ncd\n", "j" => "ab\nc|d\n";
    down_arrow_moves_down ["normal:<Down>"] "a|b\ncd\n", "<Down>" => "ab\nc|d\n";
    j_remembers_the_column_across_short_lines ["normal:j"] "abc|d\nx\nabcd\n", "jj" => "abcd\nx\nabc|d\n";
    h_on_an_empty_line_keeps_the_column ["normal:h", "normal:j"] "ab|cd\n\nabcd\n", "jhj" => "abcd\n\nab|cd\n";
    k_moves_up ["normal:k"] "ab\nc|d\n", "k" => "a|b\ncd\n";
    up_arrow_moves_up ["normal:<Up>"] "ab\nc|d\n", "<Up>" => "a|b\ncd\n";
    a_count_repeats_a_motion ["normal:{count}"] "|a\nb\nc\nd\n", "2j" => "a\nb\n|c\nd\n";
    a_count_may_contain_zero ["normal:{count}"] "|abcdefghijklm", "10l" => "abcdefghij|klm";

    w_goes_to_the_next_word ["normal:w"] "|foo.bar baz", "w" => "foo|.bar baz";
    w_goes_on_in_the_next_line ["normal:w"] "one |two\n  three\n", "w" => "one two\n  |three\n";
    big_w_skips_punctuation ["normal:W"] "|foo.bar baz", "W" => "foo.bar |baz";
    b_goes_back_to_the_word_start ["normal:b"] "foo.bar b|az", "bb" => "foo.|bar baz";
    big_b_skips_punctuation ["normal:B"] "foo.bar |baz", "B" => "|foo.bar baz";
    e_goes_to_the_word_end ["normal:e"] "|foo.bar baz", "e" => "fo|o.bar baz";
    big_e_skips_punctuation ["normal:E"] "|foo.bar baz", "E" => "foo.ba|r baz";
    ge_goes_back_to_the_previous_word_end ["normal:ge"] "a foo.b|ar", "ge" => "a foo|.bar";
    big_ge_skips_punctuation ["normal:gE"] "a foo.b|ar", "gE" => "|a foo.bar";

    zero_goes_to_the_line_start ["normal:0"] "x\n  ab|c", "0" => "x\n|  abc";
    home_goes_to_the_line_start ["normal:<Home>"] "x\n  ab|c", "<Home>" => "x\n|  abc";
    caret_goes_to_the_first_non_blank ["normal:^"] "x\n  ab|c", "^" => "x\n  |abc";
    dollar_goes_to_the_last_character ["normal:$"] "|abc\nx", "$" => "ab|c\nx";
    end_goes_to_the_last_character ["normal:<End>"] "|abc\nx", "<End>" => "ab|c\nx";

    gg_goes_to_the_first_line ["normal:gg"] "  one\ntwo\n|three\n", "gg" => "  |one\ntwo\nthree\n";
    gg_with_a_count_goes_to_that_line ["normal:gg"] "one\ntwo\n|three\n", "2gg" => "one\n|two\nthree\n";
    big_g_goes_to_the_last_line ["normal:G"] "|one\ntwo\n  three\n", "G" => "one\ntwo\n  |three\n";
    big_g_with_a_count_goes_to_that_line ["normal:G"] "one\ntwo\n|three\n", "1G" => "|one\ntwo\nthree\n";
    percent_goes_to_the_matching_bracket ["normal:%"] "f|(a, [b(c)])", "%" => "f(a, [b(c)]|)";
    percent_goes_back_from_a_closing_bracket ["normal:%"] "f(a, [b(c)|])", "%" => "f(a, |[b(c)])";
    percent_looks_for_a_bracket_on_the_line ["normal:%"] "|if (a)", "%" => "if (a|)";
    closing_brace_goes_past_the_paragraph ["normal:}"] "|a\nb\n\nc\n", "}" => "a\nb\n|\nc\n";
    opening_brace_goes_before_the_paragraph ["normal:{"] "a\n\nb\n|c\n", "{" => "a\n|\nb\nc\n";

    f_finds_a_character ["normal:f{char}"] "|a,b,c", "f," => "a|,b,c";
    f_with_a_count_finds_the_nth ["normal:f{char}"] "|a,b,c", "2f," => "a,b|,c";
    f_stays_on_its_line ["normal:f{char}"] "|ab\n,c", "f," => "|ab\n,c";
    big_f_finds_backwards ["normal:F{char}"] "a,b,|c", "F," => "a,b|,c";
    t_stops_before_a_character ["normal:t{char}"] "|ab,c", "t," => "a|b,c";
    big_t_stops_after_a_character ["normal:T{char}"] "a,bc|d", "T," => "a,|bcd";
    semicolon_repeats_a_find ["normal:;"] "|a,b,c", "f,;" => "a,b|,c";
    semicolon_repeats_a_till ["normal:;"] "|ab,cd,e", "t,;" => "ab,c|d,e";
    comma_repeats_a_find_the_other_way ["normal:,"] "|a,b,c", "2f,," => "a|,b,c";

    mark_line_jump_goes_to_the_first_non_blank ["normal:m{mark}", "normal:'{mark}"] "  on|e\ntwo\n", "maj'a" => "  |one\ntwo\n";
    exact_mark_jump_goes_to_the_character ["normal:m{mark}", "normal:`{mark}"] "  on|e\ntwo\n", "maj`a" => "  on|e\ntwo\n";
    a_mark_moves_with_its_text ["normal:`{mark}"] "x\na|b\n", "maggOnew<Esc>`a" => "new\nx\na|b\n";

    w_stops_at_an_empty_line ["normal:w"] "|a\n\nb\n", "w" => "a\n|\nb\n";
    w_goes_to_the_end_of_the_last_word ["normal:w"] "a |bcd\n", "w" => "a bc|d\n";
    w_with_a_count_crosses_lines ["normal:w"] "|a b\nc d\n", "3w" => "a b\nc |d\n";
    b_goes_back_to_the_line_before ["normal:b"] "ab cd\n  |e\n", "b" => "ab |cd\n  e\n";
    b_stops_at_an_empty_line ["normal:b"] "a\n\n|b\n", "b" => "a\n|\nb\n";
    e_goes_on_in_the_next_line ["normal:e"] "a|b\n\n  cd\n", "e" => "ab\n\n  c|d\n";
    e_with_a_count ["normal:e"] "|ab cd ef\n", "2e" => "ab c|d ef\n";
    ge_goes_back_to_the_line_before ["normal:ge"] "ab cd  \n  |e\n", "ge" => "ab c|d  \n  e\n";
    big_b_goes_back_to_the_line_before ["normal:B"] "a.b\n|c\n", "B" => "|a.b\nc\n";
    big_e_goes_on_in_the_next_line ["normal:E"] "|a\n b.c d\n", "E" => "a\n b.|c d\n";
    big_w_goes_on_in_the_next_line ["normal:W"] "a |b.c\n  d.e\n", "W" => "a b.c\n  |d.e\n";
    k_stops_at_the_first_line ["normal:k"] "a|b\ncd\n", "k" => "a|b\ncd\n";
    j_stops_at_the_last_line ["normal:j"] "ab\nc|d\n", "j" => "ab\nc|d\n";
    dollar_then_j_stays_at_the_line_end ["normal:$", "normal:j"] "|a\nabc\nab\n", "$jj" => "a\nabc\na|b\n";
    dollar_on_an_empty_line ["normal:$"] "a\n|\nb\n", "$" => "a\n|\nb\n";
    caret_on_a_blank_line ["normal:^"] "|   \n", "^" => "  | \n";
    percent_matches_square_brackets ["normal:%"] "|[a [b] c]\n", "%" => "[a [b] c|]\n";
    percent_goes_back_over_square_brackets ["normal:%"] "[a [b] c|]\n", "%" => "|[a [b] c]\n";
    percent_matches_braces_over_lines ["normal:%"] "f |{\n  {}\n}\n", "%" => "f {\n  {}\n|}\n";
    percent_goes_back_over_braces ["normal:%"] "f {\n  {}\n|}\n", "%" => "f |{\n  {}\n}\n";
    percent_goes_back_over_parentheses ["normal:%"] "(a (b) c|)\n", "%" => "|(a (b) c)\n";
    percent_stays_without_a_partner ["normal:%"] "a |( b\n", "%" => "a |( b\n";
    percent_stays_without_a_bracket ["normal:%"] "a |b\n", "%" => "a |b\n";
    closing_brace_skips_blank_lines ["normal:}"] "a\n|\n\nb\nc\n\nd\n", "}" => "a\n\n\nb\nc\n|\nd\n";
    closing_brace_with_a_count ["normal:}"] "|a\n\nb\n\nc\n", "2}" => "a\n\nb\n|\nc\n";
    closing_brace_in_the_last_paragraph ["normal:}"] "a\n\n|bc\nde\n", "}" => "a\n\nbc\nd|e\n";
    opening_brace_skips_blank_lines ["normal:{"] "a\n\nb\n\n|\nc\n", "{" => "a\n|\nb\n\n\nc\n";
    opening_brace_in_the_first_paragraph ["normal:{"] "ab\nc|d\n\ne\n", "{" => "|ab\ncd\n\ne\n";
    gg_past_the_end_goes_to_the_last_line ["normal:gg"] "|a\nb\n", "9gg" => "a\n|b\n";
    f_does_not_find_the_character_it_is_on ["normal:f{char}"] "|a a a\n", "fa" => "a |a a\n";
    f_with_a_count_too_high_stays ["normal:f{char}"] "|a,b\n", "2f," => "|a,b\n";
    big_t_next_to_the_character_stays ["normal:T{char}"] "a,|b\n", "T," => "a,|b\n";
    comma_after_a_backward_find_goes_forward ["normal:,"] "a,b,|c,d\n", "F,," => "a,b,c|,d\n";
    semicolon_with_a_count ["normal:;"] "|a,b,c,d\n", "f,2;" => "a,b,c|,d\n";
    motions_step_over_wide_characters ["normal:w", "normal:l"] "|한글 나라 🎉 x\n", "wwl" => "한글 나라 🎉| x\n";
    dollar_with_a_count_goes_down ["normal:$"] "|ab\ncd\n", "2$" => "ab\nc|d\n";
    ge_stops_at_an_empty_line ["normal:ge"] "a\n\n|b\n", "ge" => "a\n|\nb\n";
    e_skips_an_empty_line ["normal:e"] "|a\n\nbc\n", "e" => "a\n\nb|c\n";
    w_does_not_stop_at_a_line_of_spaces ["normal:w"] "|a\n  \nb\n", "w" => "a\n  \n|b\n";
    b_goes_from_one_empty_line_to_the_next ["normal:b"] "a\n\n|\nb\n", "b" => "a\n|\n\nb\n";
    j_stays_at_the_line_end_after_a_count ["normal:$"] "|ab\ncd\nefgh\n", "2$j" => "ab\ncd\nefg|h\n";
}
