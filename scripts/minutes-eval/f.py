import sys,re,glob,os
sys.path.insert(0,'.'); from run import norm,stem,sw,locate,RS,HEDGE,HOUT,NEG; from meetings import M
NUM=set("one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty thirty forty fifty sixty seventy eighty ninety hundred thousand first second third fourth fifth ninth twelfth fifteenth twentieth monday tuesday wednesday thursday friday saturday sunday january february march april may june july august september october november december".split())
def support(text,lines,span=8):
    body=re.sub(r'^\*\*.*?\*\*\s*[—:-]*\s*','',text); ws=[w for w in dict.fromkeys(sw(body)) if w not in RS]
    L=[{stem(x) for x in norm(l).split()} for l in lines]; best=(-1,0)
    for i in range(len(L)):
        u=set().union(*L[i:i+span]); s=sum(w in u for w in ws)
        if s>best[0]: best=(s,i)
    u=set().union(*L[best[1]:best[1]+span]); allw=set().union(*L)
    miss=[w for w in ws if w not in u]
    raw=norm(body).split(); hard=[w for w in raw if (w.isdigit() or w in NUM) and stem(w) not in u and w not in('one','first','second','may')]
    names=[w for w in re.findall(r"(?<=[a-z,] )([A-Z][a-z]+)",body) if stem(w.lower()) not in allw]
    return (best[0]/max(1,len(ws)),best[1],miss,hard,names)
def show(out,lines,times=None):
    tops=[];said=[]
    for l in out.splitlines():
        l=l.strip(); m=re.match(r'^[-*\s\d.]*SAID\W*?:\s*(.*)$',l)
        if m: said.append(m[1].strip(' "“”*')); continue
        l=re.sub(r'^[-\s\d.]*(\*\*)?TOPIC:?(\*\*)?:?\s*','',l)
        m=re.match(r'^[-*\s]*(.{3,70}?)\**\s*(?:—|–|:| - )\s*\**\s*(.{15,})$',l)
        if m: tops.append('**'+m[1].strip('* ')+'** — '+m[2])
    ts=lambda i:'' if not times else f"{times[i]//60:02}:{times[i]%60:02} "
    ok=[]
    for t in tops:
        s,i,miss,hard,names=support(t,lines); bad=s<.6 or hard or names
        print(f"  {ts(i)}[{'CHECK' if bad else 'ok'} {s:.2f}{' '+str(hard+names) if hard or names else ''} miss={','.join(miss)}] {t}")
        if not bad: ok.append(t)
    for q in said:
        r=locate(q,lines); print(f"  {ts(r[0]) if r else ''}[{'SAID' if r else 'DROP'}] \"{q}\"")
    return ok,[q for q in said if locate(q,lines)]
if __name__=='__main__':
    F=N=0
    for k,m in M.items():
        f=f'{sys.argv[1]}/{k}.out'
        if not os.path.exists(f): continue
        print('\n##',k); ok,sd=show(open(f,encoding='utf-8').read(),m['t'].splitlines()); txt="\n".join(ok+sd).lower()
        miss=[p for p in m['facts'] if not re.search(p,txt)]; F+=len(m['facts'])-len(miss); N+=len(m['facts'])
        print('  missed',miss,'TRAPS',[t for t in ok if any(re.search(p,t.lower()) for p in m['bad'])])
    print('\nTOTAL facts',F,'/',N)
    for f in sorted(glob.glob(sys.argv[2]+'/*.out')) if len(sys.argv)>2 else []:
        src=[l.split('\t',1) for l in open(f[:-3]+'src',encoding='utf-8').read().split('\n')]
        print('\n##',os.path.basename(f)); show(open(f,encoding='utf-8').read(),[x[1] for x in src],[int(x[0]) for x in src])
