#!/bin/sh
# Makes the folder that is kept from a release, for tests/reader.rs. It stores this and that with the
# published program, writes a text that cites it in many ways, and prints both, with what that
# program says of the text, as one JSON file. After each release, with its Linux archive unpacked:
#
#   docker run --rm -i --hostname laptop -v "$PWD/evid:/usr/local/bin/evid:ro" \
#     rust:1.95-trixie sh -s < tests/kept/make.sh > tests/kept/0.2.0.json
#
# The container keeps the names of real people and machines out of it.
set -eu
export HOME=/home/ana USER=ana EVID_BY=ana TZ=UTC
mkdir -p "$HOME/project/.evid" && cd "$HOME/project"
add() { evid add "$@" 2>/dev/null || true; }

printf 'Card;Fee\nGreen;45\nGold;95\n' > fees.csv
old=$(add fees.csv --in T-1 --from https://example.org/fees --when 2026-11-01)
printf 'Card;Fee\nGreen;45\nGold;105\n' > fees.csv
new=$(add fees.csv --in T-1 --from https://example.org/fees --when 2026-11-08)
printf '<html><h1>Fees</h1><p>The annual fee is\nwaived in year one.</p><p>第 3 条：年费 100 元。</p></html>\n' > page.html
page=$(add page.html --in T-1 --from https://example.org/page --when 2026-11-02)
failed=$(add --in T-1 --name orders.txt -- sh -c 'echo 12 orders; echo "too late" >&2; exit 3' | head -1)
printf 'From: Ben <ben@example.org>\nDate: Mon, 2 Nov 2026 09:15:00 +0100\nSubject: Lease\n\nThe lease ends in May.\n' > lease.eml
mail=$(add lease.eml --in mail/2026 --from ben)
printf '{"time":"2026-11-03T10:00:00Z","from":"Ann","text":"Bring the \\"blue\\" folder"}\n{"time":"2026-11-03T10:01:00Z","from":"Ben","text":"It costs 1,250 now"}\n' > chat.jsonl
chat=$(add chat.jsonl --in chat --from Ann)
printf '保单号 A-17，到期日 2031 年 5 月。\n' > 保单.txt
policy=$(add 保单.txt --in T-1 --from the-insurer)
printf 'This belongs to another case.\n' > other.txt
wrong=$(add other.txt --in T-1)
evid add "$wrong" --wrong "another case" > /dev/null 2>&1
printf 'We meet at noon.\n' > plan.txt
plan=$(add plan.txt --in old/deep)
mv .evid/old .evid/new
short=.evid/$(basename "$page" .html | sed 's/.*\.//')

cat > text.md <<END
- Before: $old "Gold;95", and since:
- $new "Gold;105".
- The page says $page "The annual fee is waived in year one".
- With marks of its own: \`$page\` “第3条：年费100元”
- Only capitals differ: $page "the annual fee"
- Not there: $page "waived in year two"
- Not a whole word: $new "Gold;10"
- By its line: $new#3 "Gold;105"
- By another line: $new#2 "Gold;105"
- By none that it has: $new#9
- By its digits: $short "Fees"
- A letter: $mail "The lease ends in May."
> A message, quoted: $chat#1 "Bring the
> \"blue\" folder"
- And $chat#2 "1,250"
- But not $chat#2 "250"
- 到期日见 $policy 「到期日 2031 年 5 月」。
- What failed: $failed "12 orders"
- A mistake: $wrong "another case"
- Moved by hand: $plan "We meet at noon."
- No words: $page
- An example: .evid/T-1/fees.0000000000000000.csv "any"
- Never stored: .evid/T-1/fees.0123456789abcdef.csv "any"
- {"why": "see $page \"waived in year one\"", "ok": "true"}
END

# From 0.2.0 on: each of several quotes, and what a page has for its scripts alone.
case $(evid --version) in "evid 0.1."*) ;; *)
printf '<html><p>Terms</p><script>{"said": "It closes on two dates"}</script></html>\n' > terms.html
terms=$(add terms.html --in T-1 --from https://example.org/terms --when 2026-11-02)
cat >> text.md <<END
- Both are there: $page "Fees", "The annual fee is waived in year one"
- One of two is not: $page "Fees", "waived in year two"
- With nothing between: $policy 「保单号 A-17」「2031 年 5 月」
- Words of the writer are no quote: $page "Fees" and not "something else"
- Only for a script: $terms "It closes on two dates"
END
esac

python3 - <<'END'
import json, os, subprocess
files = {}
for folder, _, names in os.walk(".evid"):
    for name in names:
        path = os.path.join(folder, name)
        files[path] = open(path, encoding="utf-8").read()
said = json.loads(subprocess.run(["evid", "check", "text.md", "--json"], capture_output=True).stdout)
keys = ("at", "cite", "bytes", "words", "means")
says = [{key: thing[key] for key in keys if key in thing} for thing in said["things"] if thing["cite"]]
whole = subprocess.run(["evid", "check"], capture_output=True).returncode
kept = {"evid": said["evid"], "whole": whole, "says": says, "text": open("text.md").read(), "files": files}
print(json.dumps(kept, ensure_ascii=False, indent=1, sort_keys=True))
END
