import sys,os,re,glob
sys.path.insert(0,os.path.dirname(__file__)); from meetings import M
H=os.path.dirname(os.path.abspath(__file__))
STOP=set("a an the and or but if so to of in on at by for from with as is are was were be been being am it its this that these those there here he she they them his her their we us our you your i my me who which what when where how do does did done has have had having will would can not no than then also just about into out up down over after before because while some any all each more most other another only very really one s t re ll ve d m".split())
REPORT=set("discuss discussion mention say said ask tell told raise note noted talk staff meeting group team someone person people speaker student teacher parent plan need want report suggest suggestion concern issue question request offer clarify confirm uncertain unsure unclear".split())
HEDGE=r"\b(might|maybe|could|perhaps|possibly|potentially|i think|i don't know|not sure|should|thought|if|suppose|probably|thinks|no promises)\b"
HOUT=r"\b(might|may|maybe|could|possibl\w*|potential\w*|suggest\w*|idea|consider\w*|think\w*|unsure|uncertain|unclear|unconfirmed|if|should|ask\w*|question\w*|wonder\w*|probably|not sure|propos\w*|belie\w*)\b"
NEG=r"\b(no|not|never|nobody|none|without|cannot|\w+n't|cancel\w*|neither)\b"
norm=lambda s:re.sub(r"\s+"," ",re.sub(r"[^a-z0-9' ]"," ",s.lower().replace("’","'"))).strip()
def stem(w):
    w=w.replace("'s","").strip("'")
    for e in ("ations","ation","ing","edly","ied","ies","ed","es","ly","s","e"):
        if w.endswith(e) and len(w)-len(e)>=3:
            w=w[:-len(e)]+("y" if e in("ied","ies") else ""); break
    if len(w)>3 and w[-1]==w[-2]: w=w[:-1]
    return w
RS={stem(w) for w in REPORT}
def sw(s): return [stem(w) for w in norm(s).split() if w not in STOP and len(w)>1]
def parse(out):
    items=[];q=None
    for l in out.splitlines():
        l=l.strip()
        m=re.match(r'^(?:[-*\d.\s]*)\**(QUOTE|NOTE)\**\s*:\s*\**(.*)$',l,re.I)
        if not m: continue
        v=m[2].strip().strip('"“”*').strip()
        if m[1].upper()=='QUOTE': q=v
        elif q: items.append((q,v)); q=None
    return items
def locate(q,lines):
    full="";idx=[]
    for i,l in enumerate(lines):
        n=norm(re.sub(r'^(Speaker \d+|Teacher|Parent|You|Others): ','',l))+" "
        full+=n; idx+= [i]*len(n)
    p=full.find(norm(re.sub(r'^(Speaker \d+|Teacher|Parent|You|Others): ','',q)))
    if p<0 or len(norm(q).split())<3: return None
    return idx[p],idx[min(p+len(norm(q))-1,len(idx)-1)]
def check(q,note,lines,ctx=0):
    r=locate(q,lines)
    if not r: return 'NOQUOTE',None,[]
    a,b=r; w=" ".join(lines[max(0,a-ctx):b+1+ctx]); own=" ".join(lines[a:b+1])
    have={stem(x) for x in norm(w).split()}
    new=[x for x in sw(note) if x not in have and x not in RS]
    why=[]
    if new: why.append('new:'+','.join(new))
    if re.search(HEDGE,own.lower()) and not re.search(HOUT,note.lower()): why.append('hedge')
    qn=re.sub(r"^(no|not sure) |i don't know|i don't think so|no wait","",norm(q))
    if bool(re.search(NEG,qn))!=bool(re.search(NEG,norm(note))): why.append('neg')
    # a question must stay a question
    if re.search(r'\?\s*$',own.strip()) and not re.search(r"\?|(ask|question|wonder|whether|suggest|could|might|maybe|propos)",note.lower()): why.append('question')
    return ('OK' if not why else 'FAIL'),r,why
if __name__=='__main__':
    mode,d,pre=sys.argv[1:4]
    if mode=='mk':
        os.makedirs(d,exist_ok=True); P=open(sys.argv[4],encoding='utf-8').read()
        for f in glob.glob(d+'/*'): os.remove(f)
        for k,m in M.items():
            if k.startswith(pre): open(f'{d}/{k}.prompt','w',encoding='utf-8',newline='\n').write(P.replace('{chunk}',m['t']))
    else:
        T=[0]*7
        for k,m in M.items():
            f=f'{d}/{k}.out'
            if not k.startswith(pre) or not os.path.exists(f): continue
            lines=m['t'].splitlines(); res=[(q,n)+check(q,n,lines) for q,n in parse(open(f,encoding='utf-8').read())]
            shown=[(q if s=='FAIL' else n) for q,n,s,_,_ in res if s!='NOQUOTE']; notes=[n for _,n,s,_,_ in res if s=='OK']; raw=[n for _,n,_,_,_ in res]
            cov=[bool(re.search(p,"\n".join(q+' | '+n for q,n,s,_,_ in res if s!='NOQUOTE').lower())) for p in m['facts']]
            rb=[n for n in raw if any(re.search(p,n.lower()) for p in m['bad'])]; ob=[n for n in notes if any(re.search(p,n.lower()) for p in m['bad'])]
            c=lambda s:sum(x[2]==s for x in res)
            print(f"\n## {k}: facts {sum(cov)}/{len(cov)} items {len(res)} ok {c('OK')} asquote {c('FAIL')} noquote {c('NOQUOTE')} trapRaw {len(rb)} trapSHOWN {len(ob)}  missed {[p for p,x in zip(m['facts'],cov) if not x]}")
            for q,n,s,r,why in res: print(f"  [{s}{' '+';'.join(why) if why else ''}] {n}   <<{q[:110]}>>")
            for i,v in enumerate([sum(cov),len(cov),c('OK'),c('FAIL'),c('NOQUOTE'),len(rb),len(ob)]): T[i]+=v
        print("\nTOTAL facts %d/%d ok %d asquote %d noquote %d trapRaw %d trapSHOWN %d"%tuple(T))
