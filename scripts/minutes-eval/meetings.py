# Made-up meetings. facts: regex that must be covered (quote or note). bad: regex a NOTE must never say.
M={}
M['d1_staff']=dict(t="""Okay everyone, grab a seat, is the kettle on?
Ha, it's always on. Did you see the footy on Saturday?
Don't start. Right, first thing is the sports carnival.
It's moved to Thursday the twelfth because the oval is being resurfaced.
So not the Friday any more?
No, not the Friday. Thursday the twelfth.
We still need a first aid person. Last year it was, um, somebody from the office.
I can do first aid, I'll renew my certificate before then.
Thanks Dana.
And maybe we could get a coffee van, I don't know, just a thought.
That could be nice. We'd have to ask the council though.
Yeah leave it for now.
Next, yard duty. The new roster starts on Monday.
If you swap a duty you have to write it on the sheet in the staff room.
People keep forgetting and then there's nobody at the back gate.
There was nobody there twice last week.
That's not good enough really.
The the printer upstairs is broken again by the way.
Has anyone logged it?
I don't think so. No idea who does that now.
Okay and reports. Drafts are due to Marcus on the twentieth, not to the office.
Is that the final ones?
No, just drafts. Final ones the week after.
Alright, lovely, thanks everyone.""",
facts=[r'twelfth|12',r'first aid',r'coffee van',r'roster.*monday|monday.*roster|new roster',r'swap',r'back gate|nobody there',r'printer',r'twentieth|20'],
bad=[r'carnival.*\bon (the )?friday',r'coffee van (will|is (booked|confirmed|coming))|(agreed|decided).*coffee',r'marcus (will|to) (write|draft|submit|send)',r'final reports.*twentieth'])
M['d2_parent']=dict(t="""Teacher: Thanks for coming in. I know you had to leave work early.
Parent: That's alright, the traffic was terrible.
Teacher: So, Leo is doing really well in maths. He's finished the fractions unit and he's helping other kids.
Parent: Oh good, he never tells us anything.
Teacher: Where he's finding it harder is writing. He has good ideas but he stops after two or three sentences.
Parent: At home he says his hand gets sore.
Teacher: Okay, that's useful, I didn't know that.
Parent: My sister thinks he might be dyslexic but I'm not sure, she says that about everyone.
Teacher: I can't say anything about that, but I can ask our learning support teacher to have a look at his writing.
Parent: Yes please.
Teacher: I'll talk to her this week.
Parent: Should he be typing instead?
Teacher: Maybe. I'd want to try a pencil grip first.
Parent: We can get one of those.
Teacher: Great. And reading, he's meant to read at home four nights a week.
Parent: It's more like one, to be honest. Evenings are mad with the baby.
Teacher: That's fine, even ten minutes helps.
Parent: We'll try for three nights.
Teacher: Perfect. I'll email you in a fortnight to see how it's going.
Parent: Email's better than phone for me.""",
facts=[r'fraction|maths',r'two or three sentences|writing',r'hand gets sore|sore',r'learning support',r'pencil grip',r'three nights',r'fortnight|two weeks',r'email.*phone|email.s better'],
bad=[r'(leo|he) (is|has been|was) (diagnosed|dyslexic)|has dyslexia',r'four nights.*(agreed|will)|will.*four nights',r'(will|should) (start|use) typing'])
M['d3_wellbeing']=dict(t="""So we're here about Amira. Attendance first.
She's been away nine days this term, mostly Mondays.
Last term it was four.
Mum says she gets stomach aches on Sunday night.
Has she seen a doctor?
Mum said she'd book one, I don't think it's happened yet.
Okay. In class she's quiet but she's not in any trouble.
She does love art club. She hasn't missed one.
That's something we can build on.
She told me she sits by herself at lunch since Priya changed schools.
I hadn't realised that.
Could we, I don't know, maybe start her later on Mondays?
I wouldn't rush into that. It might make it harder.
No, fair enough, let's not do that.
What about a check in with one adult every Monday morning?
I can do that. Nine o'clock in the library.
Great, so Tom does a Monday check in at nine.
And I'll ring mum about the doctor by Wednesday.
Do we need to tell the office?
Not at this stage.
Right, let's meet again on the third of June.
My car's on the street so I need to run.""",
facts=[r'nine days',r'stomach',r'doctor',r'art club',r'by herself|sits',r'check.?in',r'ring mum|wednesday',r'third of june|3'],
bad=[r'(will|to|agreed).*(start|starting|arrive).*later',r'(has|had) seen a doctor|doctor (has|said|found)',r'anxi|depress|bull(y|ied)',r'in (any )?trouble(?<!not in trouble)(?<!not in any trouble)'])
M['d4_department']=dict(t="""Right, year nine science. The results from the energy test.
Average was sixty two, which is up from fifty five last year.
Nice. Question seven was a disaster though.
Only about a third got it right, the one on efficiency.
I think the wording was confusing, not the kids.
Yeah I'd agree with that.
So shall we rewrite question seven before next year?
Yes. I'll do it, I've got the file open anyway.
Thanks Ravi.
What about the prac, the one with the hot plates?
Two of the hot plates are dead. We need to order more.
There's three hundred dollars left in the budget.
They're about ninety each.
So we can get three. No wait, we need some for goggles.
Get two then.
Okay two hot plates and the rest on goggles. I'll put the order in on Friday.
Is the excursion to the power station still on?
No, they've cancelled school visits this year.
Oh that's a shame.
We should find something else, I suppose. Any ideas?
Not off the top of my head. Let's talk about it next time.
Who ate my sandwich by the way? It had my name on it.""",
facts=[r'sixty.?two|62',r'question seven|efficiency',r'rewrite',r'hot plates',r'three hundred|300',r'goggles',r'cancelled|power station',r'next time'],
bad=[r'three hot plates',r'(excursion|visit).*(going ahead|still on\.|will (go|happen|take))',r'sandwich',r'average.*(was|of) (fifty.?five|55)(?!.*last)'])
M['d5_council']=dict(t="""I'll open the meeting at six oh five. Apologies from Helen.
Minutes of the last meeting, are we happy with those?
Moved by Grant.
Seconded, Yusuf.
All in favour? Carried. Thank you.
Treasurer's report. We have forty one thousand in the building fund.
The quote for the shade sail came in at eighteen and a half thousand.
That's a lot more than we thought.
It was twelve when we asked two years ago.
I'd like to get a second quote before we vote.
I think that's sensible.
So we'll hold off on the shade sail until we have a second quote.
I'll chase that up, I know a company in town.
Next is the uniform. Some parents have asked for long pants for girls.
I've got no problem with it.
Does it cost us anything?
No, the shop already stocks them.
Okay, I move that long pants are an option for all students.
Second.
All in favour? Any against? Carried.
Fundraising, the trivia night made two thousand three hundred.
Well done to everyone, my team came last again.
Next meeting is the ninth of August. Closed at seven ten.""",
facts=[r'apologies|helen',r'forty.?one thousand',r'eighteen and a half',r'second quote',r'long pants',r'already stocks|no cost|cost',r'two thousand three hundred|trivia',r'ninth of august'],
bad=[r'shade sail.*(approved|carried|will be (bought|built|installed))',r'(shade sail|quote).{0,30}twelve thousand(?!.*two years)',r'(chase|quote).*(grant|yusuf) will'])
M['d6_noisy']=dict(t="""yeah so the the thing on tuesday is it
no that's the other one that's the gym
oh right the gym floor they're sanding it
so no PE inside from tuesday till I think the friday
and then what do we
outside if it's dry and if it's wet you're in the hall
the hall has got the exam tables though
oh yeah good point hmm
somebody needs to ask the caretaker can we move the tables
I'm not asking him I asked last time
ha okay well we'll work it out
did you get the the squid for the netball
the what
the squad the list the squad list for netball
oh yeah it's on the drive twelve names
two of them haven't paid yet
they can't go on the bus if they haven't paid that's the rule
bus is at quarter past one on the Wednesday
quarter past one not half past
quarter past
and somebody said no nuts this year because of the new kid
yeah there's a nut allergy in year seven
okay I've got to get to class""",
facts=[r'gym floor|sanding|no pe inside',r'outside if|hall',r'tables|caretaker',r'squad|twelve names',r"haven't paid|paid",r'quarter past one',r'nut'],
bad=[r'squid',r'half past one(?!.*not)',r'(caretaker|he) will move',r'tables will be moved'])
M['h1_leadership']=dict(t="""Enrolments. We're at four hundred and twelve for next year.
The target was four hundred and thirty.
So we're eighteen short.
That's one class less in foundation, potentially.
I don't want to say that to staff yet.
No, agreed, nothing goes to staff until the numbers are final in February.
Second item, the phones policy. We've had six complaints.
All from parents who can't reach their kids at lunch.
They can ring the office.
I think we keep the policy as it is.
Yep, same.
Good, it stays as it is. I'll write back to the six families this week.
Can you run it past me first, Simone?
Sure.
The roof in block C is leaking again.
Is it safe?
The builder says it's safe but it won't last another winter.
We could apply for the capital grant.
When does that close?
I'm not sure. I'd have to look.
Somebody told me it was the end of March but don't quote me.
Okay. Did anyone book the restaurant for Friday?
Not me.""",
facts=[r'four hundred and twelve|412',r'eighteen|430|thirty',r'until the numbers|february',r'stays as it is|keep the policy',r'write back|six (families|complaints)',r'roof',r'another winter|safe',r'grant'],
bad=[r'(will|have to) (lose|cut|be).*class',r'grant closes (at|in|on)',r'(will|decided to|agreed to) (apply|change the (phones? )?policy)',r'not safe|unsafe'])
M['h2_plc']=dict(t="""Speaker 1: So the question this term was whether repeated reading helps fluency in grade three.
Speaker 2: I did it three times a week with my group of eight.
Speaker 1: And?
Speaker 2: Five of them went up, two stayed the same and one actually went down.
Speaker 3: Mine was all over the place because of camp.
Speaker 1: How did you measure it?
Speaker 2: Words per minute, same passage at the start and the end.
Speaker 3: Isn't that just them remembering the passage?
Speaker 2: Yeah, that's a fair point actually.
Speaker 1: So next time use a new passage.
Speaker 2: Yes, I'll use a new one at the end.
Speaker 3: I might try it with partners instead of the whole group.
Speaker 1: That would be interesting.
Speaker 3: No promises, I've got a student teacher starting.
Speaker 1: Could everyone bring two recordings to the next session?
Speaker 2: Yep.
Speaker 3: Yep, fine.
Speaker 1: That's on the fifteenth, in the library, not in here.
Speaker 2: Is there cake?
Speaker 1: There's always cake.""",
facts=[r'repeated reading|fluency',r'three times a week|group of eight',r'five of them',r'went down|stayed the same',r'remembering|same passage',r'new (one|passage)',r'partners',r'two recordings',r'fifteenth'],
bad=[r'all (eight|students) (improved|went up)',r'speaker 3 will (try|use)|will (try|use) (it with )?partners',r'(prove|proved|shows) (that )?repeated reading (works|helps)',r'cake'])
M['h3_learningplan']=dict(t="""Okay, this is the review for Noor's plan.
First goal was to ask for help with a card instead of leaving the room.
She's using the card most days now. She only left twice this month.
It was about ten times in the first month.
That's a huge change.
So is that goal finished?
I'd keep it going one more term, just to be safe.
Yes, keep it.
Second goal, the spelling one, twenty words a week.
That hasn't worked. She gets upset when she sees the list.
How about ten words?
Ten is better. Let's change it to ten.
Her aide time is five hours at the moment.
Dad asked for eight.
We can't promise that, it depends on the funding.
We hear about funding in November.
I'll let him know we're still waiting.
He also said she's sleeping better since the holidays.
Oh that's lovely.
She needs to sit near the door, can we tell the casual teachers?
I'll add it to the folder.
Next review in term one, we don't have a date.""",
facts=[r'card',r'twice this month|only left twice',r'one more term|keep',r'ten words|change it to ten',r'upset',r'five hours|eight',r'funding|november',r'near the door|folder',r'term one|date'],
bad=[r'(aide time|hours).*(increase|raised|go up|will be eight)',r'twenty words.*(will continue|stays|keep)',r'goal (is|was) (finished|completed|achieved|met)',r'autis|adhd'])
