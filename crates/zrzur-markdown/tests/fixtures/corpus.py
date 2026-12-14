# Inputs for make-reference.mjs: the web client's own test cases, Arabic and
# mixed-direction text, and edge cases. Writes inputs.json.
import json
ID="01FD58YK5W7QRV5H3D64KTQYX3"
CMD="01HZX5Q8J9K2M3N4P5R6S7T8V9"
c=[
# textMarks.test.ts
"__u__ **b**","__*ui*__","__**ub**__","___x___",
"normal\n-# small\n-# smaller\nnormal again","-# **bold** small","a -# b","-#nospace",
"before\n>>> one\ntwo\nthree","> one\nafter","```\ncode\n```\nbefore\n>>> quoted","```\n>>> not a quote\n```",
"```diff\n- red\n+ green\n```","+ plus",
"```ansi\n\u001b[1;31mred\u001b[0m plain\n```","```fix\nyellow\n```",
# sanitise.test.ts
"<b>not bold</b> after","first\n\n\nsecond",
# mentions / massMentions
"hi @here and @everyone","old @online",f"<@{ID}> <%{ID}>",f"hello <@{ID}>!",f"**<@{ID}>**",
f"`<@{ID}>`",f"<#{ID}> is the channel",f"<@{ID.lower()}>",
# commands
f"try </ping:{CMD}> now",f"</emoji add:{CMD}>",f"</a b c:{CMD}>",f"</مساعدة:{CMD}>","</div>","</ping:notanid>",f"</a b c d:{CMD}>",f"</Ping:{CMD}>",
# timestamps
"<t:1625923268>","<t:1625923268:R> ago","<t:1625923268:x>","<t:99999999999999999:R>","<t:9000000000000>","at <t:0:t> and <t:1:F>",
# emoji
"😀","hi 😀 there","👍🏽👨‍👩‍👧🇺🇸","❤️ ❤","1️⃣ 2","©","\uE0E1😀",f":{ID}:",f"a:{ID}:b","**😀**",
# spoilers
"||secret||","a ||b|| c","||a **b** c||","||<@"+ID+">||","x || y || z || w","||https://example.com||","||||",
"||one||\n||two||",
# links
"https://example.com","see https://example.com/a and more","www.example.com","mail me@example.com",
"[text](https://zrzur.com)","[bad](javascript:alert(1))","[rel](/relative)","<https://a.com>","[https://example.com](https://zrzur.cc/b/01M70R4TN68KPSV0TYV7GV6K6E)",
"[ref][1]\n\n[1]: https://example.com","[tel](tel:+123)","[mail](mailto:a@b.c)","ftp://files.example.com/x","[e](https://e.com \"title\")",
"https://example.com/a_(b)","مرحبا https://مثال.com",
# blocks
"# Heading","## two\n### three","> quote\n> more","> a\n\n> b","- a\n- b","1. a\n2. b","3. c\n4. d","- [x] done\n- [ ] todo",
"- a\n\n- b","* a\n  * nested","```rust\nfn main() {}\n```","    indented","`inline` code","---","a\n---","| a | b |\n|:-|-:|\n| 1 | 2 |",
"~~strike~~ ~one~","*em* _em_","**bold**","line one\nline two","hard  \nbreak",
"$$x^2$$","costs $5 and $6","$$\na+b\n$$","![img](https://a.com/x.png)","text <span>html</span>","<div>\nblock\n</div>",
"",
"   ","a\n\nb","\n\nlead","trail\n\n","- a\n\n\n- b",
# Arabic and mixed
"السلام عليكم ورحمة الله\n\nWelcome to the Quran server!\n\nآية اليوم",
"# عنوان\n\n- أول\n- second\n\n> اقتباس\n\n| اسم | name |\n| --- | --- |\n| أ | b |",
"- أول\n- second\n\n1. first\n2. ثاني\n\n> اقتباس",
"**مرحبا** __عالم__ ||سر||","-# نص صغير","مرحبا <@"+ID+"> كيف حالك؟","١٢٣ أرقام",
"> > > > > > deep",
"a\r\nb",
"x__y__z","snake_case_word","**a**__b__",
]
more=[
"&amp; &lt;tag&gt; &copy;","\\*not em\\*","\\|\\|not spoiler\\|\\|","``code with ` tick``","`<t:1625923268>`",
"[Ref][REF]\n\n[ref]: https://a.com","[a]: https://x.com\n\nno ref","**bold *both* bold**","*a **b** c*","**a","_a_b","a*b*c",
"<!-- comment -->","<script>alert(1)</script>","<img src=x onerror=alert(1)>","text <br> more","<a href=\"https://x.com\">x</a>",
"> quote with **bold**\n> and <@"+ID+">","> - list in quote","- item\n  > quote in item","1) paren","- a\n- b\n\n  para in b",
"| a | **b** |\n|---|---|\n| <@"+ID+"> | 😀 |","| a |\n|---|\n| ||s|| |","# <@"+ID+"> heading","# ||spoiler heading||",
"Setext\n===","line\n***\nline","- [x] **done**","* * *",
"||spoiler with https://zrzur.com link||","a||b||c","||**bold**||","||a\nb||","|| spaced ||",
"https://example.com.","(https://example.com)","https://example.com/path?q=1&r=2#frag","user@example.com","contact: mailto:x@y.com",
"http://localhost:3000","https://a.com/<@"+ID+">","<@"+ID+">https://a.com",
"😀😀😀","😀 :"+ID+":","🏳️‍🌈 🏴‍☠️","👋🏻 hi","#️⃣ *️⃣","🇸🇦🇪🇬","\u200C🇺",
"~~**x**~~","~~a~~b","x ~~ y","__a__b__c__","__init__","a_b_c","**__x__**",
"-# small <@"+ID+">","-# ||hidden||","text\n-# small\n\n-# alone","-#  two spaces","-# ",
"$$ a $$ and $$b$$","$$x","\\$$x$$","```\n$$x$$\n```","$$\n\\frac{1}{2}\n$$\nafter",
"```js\nconst a = 1;\n\n\nconst b = 2;\n```","```\nunclosed","~~~\ntilde\n~~~","``` c++\nint a;\n```","```Rust\nx\n```",
"a\n\n\n\nb","- a\n-\n- c","  leading spaces","tab\there","trailing  ","\u200Bzwsp",
"<t:1625923268:R><t:1625923268:t>","<t:abc>","<t:12345678901234567>","<t:1625923268:RR>","<t:-5>",
"@everyone@here","email@here.com","@Everyone","<@"+ID+"x>","<%"+ID+">","<#"+ID+"><#"+ID+">",
"مرحبا بالعالم\nhello world","hello\nمرحبا","1. واحد\n2. اثنان","- 😀\n- 🎉",">>> اقتباس\nسطر","**hello** مرحبا",
"> > nested\n> > quote","> a\nlazy continuation","+ a\n+ b","++ plus plus","+","line\n+ plus",
"- a\n  - b\n    - c\n      - d\n        - e","> > > > > > > x",
]
c.extend(more)
c.extend(["xmpp:me@chat.example","<mailto:a@b.c>","[mailto:a@b.c](mailto:a@b.c)","mailto:a@b.c and www.x.org/a", "visit www.zrzur.com/مرحبا now","a.b@c.d.e","**www.bold.com**","https://a.com/x_y_z_","<https://a.com|x>",
 "> ||a||\n> b","1. ||x||","- -# not small?","# -# heading","> -# small in quote",
 "@here's","<@01FD58YK5W7QRV5H3D64KTQYX3><@01FD58YK5W7QRV5H3D64KTQYX3>","😀\n\n😀","😀 \n 😀","1.","1. ","- ","#","##### h5\n###### h6\n####### seven"])
c.extend(["\\*\\*Text\\*\\* \\_\\_u\\_\\_ \\# no","use a || b","*hello 😀*","😀*x*","**مرحبا 😀**"])
json.dump(c,open("inputs.json","w",encoding="utf8"),ensure_ascii=False)
print(len(c))
