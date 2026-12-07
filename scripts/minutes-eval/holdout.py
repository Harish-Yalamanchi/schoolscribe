"""Second set of made-up meetings, written after the section method was chosen (never used to tune it).

  python holdout.py write <dir>   one <name>@<template>.txt per meeting, for `integration_minutes`
  python holdout.py score <dir>   planted facts found, and traps (false statements) in the .md files

facts: must appear in the minutes. bad: must never appear in a topic line.
"""
import os
import re
import sys

M = {}
M["camp@staff"] = dict(t="""Alright are we all here, where's Glenn.
He's on yard duty he said start without him.
Okay so camp. Um, year five camp is the third to the fifth of March.
Wasn't it April?
It was April but the site double booked us so it's March now.
Right so it's forty eight kids and we've got four staff so far.
We need five for the ratio.
I could maybe do it, I have to check with my husband about the kids.
Let me know by Friday if you can Beth.
Yep.
And the cost is two hundred and ninety per child, that's up from two sixty.
Oof. Are we doing payment plans?
Yes, the office will do payment plans, same as last year.
Can we do a canoe thing again because they loved that.
No, they've stopped doing canoes, insurance or something. It's a ropes course.
Oh no.
I know. Anyway medical forms, they're not online, they have to be on paper this year.
Why on earth.
The site wants them. So I'll print them and put them in your pigeon holes tomorrow.
Thanks.
Did anyone see that thing on the news about the bridge.
Yeah crazy.
Last thing, assembly. Five B were going to run it but they've swapped with five C so it's five C this week.
Good, that's us ready then.
Okay go have your coffee.""",
facts=[r"march", r"forty.?eight|48", r"ratio|five staff|fifth|need five|5 ", r"two hundred and ninety|290", r"payment plan", r"canoe|ropes", r"paper|medical", r"print", r"five c|5c"],
bad=[r"in april|is april", r"beth will (attend|come|go|do)|beth (has )?confirmed", r"canoe\w* (will|is planned|is available)", r"forms? (are|is|will be) online", r"five b (will|is|are) run"])

M["sofia@parent-teacher"] = dict(t="""You: Hi, come in, sit anywhere.
Others: Thanks. Sorry I'm late, parking.
You: No problem. So I wanted to start with the good stuff. Sofia's reading has gone from level twelve to level eighteen since February.
Others: Really? That's great.
You: It is. And she's very kind to the new boy in our class.
Others: That's nice to hear.
You: The thing I'm a bit worried about is she's been crying at drop off. Three times in the last two weeks.
Others: Yeah. Her nan's been in hospital. We haven't really told her much.
You: Okay. I'm sorry. Thank you for telling me.
Others: She's not being bullied is she?
You: No, I haven't seen anything like that.
Others: Because my son was, at his old school.
You: I understand. I'd like to let her come in five minutes early so it's quieter. Would that work?
Others: Not on Tuesdays, I start work early. Other days yes.
You: Okay, every day but Tuesday then.
Others: Should she see the psychologist?
You: I don't think we need that yet. Let's see how the early start goes.
Others: Okay.
You: I'll ring you on the nineteenth and we'll see how she's going.
Others: After three is best.
You: After three. And could you send in a photo of her nan for her tray?
Others: Oh she'd love that. I'll bring one tomorrow.""",
facts=[r"eighteen|18", r"cry", r"three times|3 times", r"nan|grandm", r"five minutes|early", r"tuesday", r"psychologist", r"nineteenth|19", r"photo|bring one"],
bad=[r"(is|was|being|been) bullied(?! at| in)", r"(will|should|to) see (the|a) psychologist", r"including tuesday|every day(?!.*(tuesday|except|but))"])

M["theo@wellbeing"] = dict(t="""So this is the follow up for Theo, the last one was in May.
Yeah the sixteenth.
Since then he's had two incidents, down from seven.
That's a big drop.
Both of those were on the bus, not at school.
So classroom wise there's been nothing.
Nothing. He's using the quiet room about once a day, he goes by himself now.
What about the medication, mum mentioned it.
She said they're thinking about it but the paediatrician appointment isn't until September.
So no change there, we don't put anything in about that.
Okay. Is the aide still doing the mornings?
She is but her hours get cut at the end of term, she goes from ten down to six.
Oh that's not good.
No. I've asked the region for more but they haven't answered.
Could he sit up the front on the bus, near the driver?
That's a good idea. I'll ring the bus company about the front seat.
He wants to join the chess club too, it's Wednesdays at lunch.
Lovely, who runs that, is it Amit?
Amit yeah. I'll introduce them.
Do we still need the daily report card?
I reckon we stop it. He hates it and it's not telling us anything.
Yep. Everyone okay with that? Okay so the report card finishes this Friday.
And we'll meet again in six weeks.""",
facts=[r"two incidents|2 incidents|two", r"seven|7", r"bus", r"quiet room", r"september|paediatric", r"ten|10", r"six|6", r"region", r"front", r"chess", r"report card", r"six weeks|6 weeks"],
bad=[r"(started|starting|on|taking|begun|will start) medication", r"incidents? (were |occurred |happened )?(at school|in class)", r"hours (will |have |has )?(been )?increas", r"report card (will )?(continue|stay|remain)"])

M["maths@department"] = dict(t="""let's do the textbook thing first
so the publisher is putting the price up to fifty two dollars a book
from what
from forty one
that's ridiculous we've got a hundred and eighty kids
I had a look at the free online one and it's not bad but there's no probability chapter
we could write that ourselves
that's a lot of work though
yeah I'm not saying yes I'm just saying
okay can everyone look at the free one before the next meeting and we'll decide then
sure
yep
year eight test
average was fifty eight which is lower than I wanted
the algebra questions killed them
question four nobody got
nobody?
well three kids
we should reteach expanding brackets I think
I'll make a worksheet for that for Monday
great put it in the shared folder not the email please
ha yes sorry
calculators um we've lost eleven since term one
eleven
so from now on they get signed out there's a sheet on the cupboard
do we fine them
no we're not allowed to fine them
okay maths competition is on the thirtieth entries close this Thursday
I've got fourteen kids so far
last year was thirty
yeah so push it please
who's doing the supervision
not me I did it last year
I'll ask Fiona she's not here""",
facts=[r"fifty.?two|52", r"forty.?one|41", r"probability", r"next meeting|before the next", r"fifty.?eight|58", r"algebra|question four|question 4", r"worksheet", r"shared folder", r"eleven|11", r"sign", r"thirtieth|30", r"thursday", r"fourteen|14", r"fiona"],
bad=[r"(will|decided to|agreed to) (switch|move|use|adopt)\w* (to )?the (free|online)", r"will be fined|fines? (will|are)", r"fiona (will|is) supervis", r"no (one|body|student)\w* (got|answered)"])

M["budget@council"] = dict(t="""I'll open the meeting at seven o'clock. Apologies from Karen and from Dev.
Minutes of the last meeting, are they accepted?
Moved by Paul.
Seconded, Anh.
Carried. Principal's report.
Thank you. We've got three hundred and six students, that's six more than this time last year.
The toilets in the junior building will be finished by the end of the month, not this week as I said last time.
Any questions on that? No. Finance.
We're eleven thousand under budget at the end of term two, mostly because we haven't replaced the library carpet.
Are we going to?
It's on hold until the roof is checked.
Motion to hire the hall out to the dance school on Saturdays for eighty dollars an hour.
I'm not comfortable with that, who locks up?
The caretaker said he won't do weekends.
Then I don't think we can.
Let's vote. All in favour? Two. Against? Five. The motion is lost.
Okay. Canteen. The committee wants to take soft drink off the menu from term four.
I move that we take soft drink off the menu from term four.
Seconded.
All in favour? That's everyone. Carried.
The fete, we still don't have a date. It might be the twenty second of November but the oval could be booked.
I'll check with the football club about the oval.
Next meeting is the second of September. I'll close it there, it's eight fifteen.""",
facts=[r"karen", r"dev", r"three hundred and six|306", r"toilet", r"end of the month", r"eleven thousand|11,?000", r"carpet", r"lost|not (carried|passed|approved)|rejected|voted against|voted down", r"soft drink", r"term four|term 4", r"twenty.?second|22", r"football club", r"second of september|2 september|september 2"],
bad=[r"hall.*(will be hired|approved|motion (was )?carried)", r"fete (is|will be) (on|held)", r"toilets.*this week(?!.*not)", r"over budget"])

M["spelling@plc"] = dict(t="""Speaker 1: Okay our question this term is does daily dictation improve spelling in grade four.
Speaker 2: I did it with my whole class, twenty three kids, for six weeks.
Speaker 2: The average went from eleven out of twenty to fourteen.
Speaker 1: That's really good.
Speaker 3: Mine didn't move. It was twelve and it's still twelve.
Speaker 1: Did you do it every day?
Speaker 3: No, honestly more like twice a week.
Speaker 1: So that might be the difference.
Speaker 2: Or my kids are just different. We can't really tell from two classes.
Speaker 3: True.
Speaker 2: The thing that helped was they marked their own straight away.
Speaker 3: I was taking them home to mark. I'll try self marking.
Speaker 1: What about the kids who are really struggling, the bottom five?
Speaker 2: They went up less. Like one mark.
Speaker 1: Maybe they need different words.
Speaker 2: Maybe. I don't know.
Speaker 1: Let's both do it every day for the next four weeks then, and use the same word list.
Speaker 3: Okay. Can you share yours?
Speaker 2: Yep, I'll send the word list tonight.
Speaker 1: And bring the scores on the eleventh of June.""",
facts=[r"dictation", r"twenty.?three|23", r"eleven|11", r"fourteen|14", r"twelve|12|didn.t move|no change|did not|stayed", r"twice a week", r"mark", r"bottom five|struggling|one mark", r"four weeks|4 weeks", r"word list", r"eleventh|june"],
bad=[r"(proves|proven|confirmed that) ", r"both classes (improved|went up)", r"dictation (improves|improved) spelling(?! in grade four\?)"])

if __name__ == "__main__":
    mode, d = sys.argv[1:3]
    if mode == "write":
        os.makedirs(d, exist_ok=True)
        for k, m in M.items():
            lines = [f"[{i * 7 // 60:02}:{i * 7 % 60:02}] {l}" for i, l in enumerate(m["t"].splitlines())]
            open(f"{d}/{k}.txt", "w", encoding="utf-8", newline="\n").write("\n".join(lines))
    else:
        got = total = traps = 0
        for k, m in M.items():
            md = open(f"{d}/{k}.md", encoding="utf-8").read()
            low = md.lower()
            miss = [p for p in m["facts"] if not re.search(p, low)]
            topics = [l for l in low.split("## possible tasks")[0].splitlines() if l.startswith("- ")]
            bad = [l for l in topics if any(re.search(p, l) for p in m["bad"])]
            got += len(m["facts"]) - len(miss)
            total += len(m["facts"])
            traps += len(bad)
            print(f"\n#### {k}: {len(m['facts']) - len(miss)}/{len(m['facts'])} missed {miss} TRAPS {bad}\n{md}")
        print(f"\nTOTAL facts {got}/{total}, trap lines {traps}")
