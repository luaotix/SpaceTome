/* Synthetic fixtures only: no writing data, settings or database is accessed. */
'use strict';
const assert=require('node:assert/strict');
const model=require('../src/writing/writing-model.js');
const source=(days=[],summaries=[])=>({...model.emptySource(),status:days.length||summaries.length?'ok':'empty',days,summaries});
const day=(date,words,durationMinutes=null,note)=>({date,words,durationMinutes,...(note===undefined?{}:{note})});
const week=(start,values,durations=[])=>values.map((value,index)=>day(model.shift(start,index),value,durations[index]??null));
let checks=0;
function check(name,action){action();checks++;console.log(`PASS ${name}`);}

check('missing days and explicit zero records remain different',()=>{
  const data=source([day('2026-11-10',0,0)]);
  const missing=model.overview(data,'2026-11-09'),zero=model.overview(data,'2026-11-10');
  assert.equal(missing.daily,null);assert.equal(zero.daily.words,0);assert.equal(zero.daily.durationMinutes,0);
  assert.equal(zero.totalWords.value,0);assert.equal(zero.totalMinutes.value,0);
  assert.equal(zero.highest.value,0);assert.equal(zero.hasData,true);
});
check('an empty source does not invent zero totals or a writing history',()=>{
  const overview=model.overview(source(),'2026-11-10'),report=model.weekReport(source(),'2026-11-10');
  assert.equal(overview.hasData,false);assert.equal(overview.totalWords.value,null);
  assert.equal(overview.totalMinutes.value,null);assert.equal(overview.highest.value,null);
  assert.equal(report.totalWords,null);assert.equal(report.totalMinutes,null);assert.equal(report.average,null);
  assert.equal(report.recordedDays,0);assert.equal(report.comparison,null);
});
check('Monday to Sunday weeks work across calendar years',()=>{
  const report=model.weekReport(source(),'2025-01-01');
  assert.equal(report.start,'2024-12-30');assert.equal(report.end,'2025-01-05');
  assert.equal(report.previousStart,'2024-12-23');assert.equal(report.expectedDays,3);
  assert.deepEqual(report.cells.map(row=>row.weekday),[0,1,2,3,4,5,6]);
  assert.equal(model.weekStart('2025-01-05'),'2024-12-30');
  assert.equal(model.weekStart('2025-01-06'),'2025-01-06');
});
check('an unfinished week excludes future dates and does not report growth',()=>{
  const data=source([...week('2026-11-02',[1,1,1,1,1,1,1]),...week('2026-11-09',[4,0,99,99,99,99,99])]);
  const report=model.weekReport(data,'2026-11-10');
  assert.equal(report.recordedDays,2);assert.equal(report.expectedDays,2);assert.equal(report.totalWords,4);
  assert.equal(report.activeDays,1);assert.equal(report.average,2);assert.equal(report.comparison,null);
  assert.equal(report.cells[2].future,true);assert.equal(report.cells[2].known,false);assert.equal(report.cells[2].words,null);
});
check('daily mean divides only by recorded dates and includes real zero',()=>{
  const report=model.weekReport(source([day('2026-11-02',600),day('2026-11-04',0),day('2026-11-08',300)]),'2026-11-10','2026-11-05');
  assert.equal(report.totalWords,900);assert.equal(report.recordedDays,3);assert.equal(report.activeDays,2);
  assert.equal(report.average,300);assert.equal(report.comparison,null);
  assert.equal(report.cells[1].known,false);assert.equal(report.cells[2].known,true);assert.equal(report.cells[2].words,0);
});
check('partial durations expose coverage instead of claiming full writing time',()=>{
  const data=source([day('2026-11-09',200,12.5),day('2026-11-10',0,0),day('2026-11-11',300,null)]);
  const overview=model.overview(data,'2026-11-11'),report=model.weekReport(data,'2026-11-11');
  assert.equal(overview.totalMinutes.source,'records');assert.equal(overview.totalMinutes.value,12.5);
  assert.equal(overview.totalMinutes.knownDays,2);assert.equal(overview.totalMinutes.recordedDays,3);
  assert.equal(report.totalMinutes,12.5);assert.equal(report.knownDurationDays,2);assert.equal(report.recordedDays,3);
  const missing=model.overview(source([day('2026-11-10',100)]),'2026-11-10').totalMinutes;
  assert.equal(missing.value,null);assert.equal(missing.knownDays,0);assert.equal(missing.recordedDays,1);
});
check('minute fractions preserve second-level input rather than rounding at import',()=>{
  const fraction=1/60,data=source([day('2026-11-10',1,fraction)]);
  assert.equal(model.normalize(data).days[0].durationMinutes,fraction);
  assert.equal(model.overview(data,'2026-11-10').totalMinutes.value,fraction);
  assert.equal(model.weekReport(data,'2026-11-10').totalMinutes,fraction);
});
check('each cumulative metric chooses its latest nonempty official snapshot',()=>{
  const data=source([day('2026-11-10',777,45)],[
    {asOf:'2026-11-01',totalWords:10000,totalMinutes:800,highestDayWords:2500,highestDayDate:'2026-10-29'},
    {asOf:'2026-11-05',totalWords:null,totalMinutes:900,highestDayWords:null},
    {asOf:'2026-11-09',totalWords:12000,totalMinutes:null,highestDayWords:3000,highestDayDate:null}
  ]);
  const report=model.overview(data,'2026-11-10');
  assert.equal(report.totalWords.value,12000);assert.equal(report.totalWords.asOf,'2026-11-09');
  assert.equal(report.totalMinutes.value,900);assert.equal(report.totalMinutes.asOf,'2026-11-05');
  assert.equal(report.highest.value,3000);assert.equal(report.highest.asOf,'2026-11-09');assert.equal(report.highest.date,null);
  assert.equal(report.totalWords.source,'summary');assert.equal(report.totalMinutes.source,'summary');
});
check('snapshots never add to daily totals or fill missing daily records',()=>{
  const data=source([day('2026-11-09',100,20),day('2026-11-10',200,30)],[{asOf:'2026-11-08',totalWords:5000,totalMinutes:400,highestDayWords:2000}]);
  const overview=model.overview(data,'2026-11-10'),report=model.weekReport(data,'2026-11-10');
  assert.equal(overview.totalWords.value,5000);assert.equal(overview.totalMinutes.value,400);
  assert.equal(report.totalWords,300);assert.equal(report.recordedDays,2);
  const only=source([],[{asOf:'2026-11-10',totalWords:5000}]);
  assert.equal(model.overview(only,'2026-11-10').hasData,true);
  assert.equal(model.weekReport(only,'2026-11-10').recordedDays,0);assert.equal(model.history(only,'2026-11-10').rows.length,0);
});
check('missing snapshot metrics fall back to explicitly bounded daily records',()=>{
  const data=source([day('2026-11-08',300,12),day('2026-11-09',900,null)],[{asOf:'2026-11-10',totalWords:5000}]);
  const report=model.overview(data,'2026-11-10');
  assert.equal(report.totalWords.source,'summary');assert.equal(report.totalMinutes.source,'records');
  assert.equal(report.totalMinutes.value,12);assert.equal(report.highest.source,'records');
  assert.equal(report.highest.value,900);assert.equal(report.highest.date,'2026-11-09');
});
check('an explicit zero snapshot is retained as authoritative',()=>{
  const report=model.overview(source([day('2026-11-10',100,20)],[{asOf:'2026-11-10',totalWords:0,totalMinutes:0,highestDayWords:0}]),'2026-11-10');
  assert.equal(report.totalWords.value,0);assert.equal(report.totalWords.source,'summary');
  assert.equal(report.totalMinutes.value,0);assert.equal(report.highest.value,0);
});
check('growth requires two fully recorded, completed Monday-Sunday weeks',()=>{
  const rows=[...week('2026-10-26',[10,10,10,10,10,10,10]),...week('2026-11-02',[20,20,20,20,20,20,20])];
  const report=model.weekReport(source(rows),'2026-11-10','2026-11-05');
  assert.deepEqual(report.comparison,{previousWords:70,delta:70,ratio:1});
  assert.equal(model.weekReport(source(rows.slice(1)),'2026-11-10','2026-11-05').comparison,null);
  assert.equal(model.weekReport(source(rows),'2026-11-08','2026-11-05').comparison,null);
});
check('a zero previous week never creates infinite percentage growth',()=>{
  const rows=[...week('2026-10-26',[0,0,0,0,0,0,0]),...week('2026-11-02',[1,1,1,1,1,1,1])];
  assert.deepEqual(model.weekReport(source(rows),'2026-11-10','2026-11-02').comparison,{previousWords:0,delta:7,ratio:null});
});
check('weekly graphics use linear ratios without inflating tiny values',()=>{
  const report=model.weekReport(source([day('2026-11-09',10000),day('2026-11-10',1)]),'2026-11-10');
  assert.equal(report.maximum,10000);assert.equal(report.cells[0].ratio,1);assert.equal(report.cells[1].ratio,.0001);assert.equal(report.cells[2].ratio,null);
});
check('history preserves descending order and inclusive calendar boundaries',()=>{
  const data=source([day('2026-10-11',1),day('2026-10-12',2),day('2026-11-10',3)]);
  assert.deepEqual(model.history(data,'2026-11-10','30').rows.map(row=>row.date),['2026-11-10','2026-10-12']);
  assert.equal(model.history(data,'2026-11-10','all').rows.length,3);
  assert.deepEqual(model.history(data,'2026-11-10','custom','2026-10-11','2026-10-12').rows.map(row=>row.date),['2026-10-12','2026-10-11']);
  assert.equal(model.history(data,'2026-11-10','custom','2026-11-10','2026-10-11').valid,false);
});
check('invalid records, duplicates and nonfinite values are never partly trusted',()=>{
  for(const data of [source([day('2026-02-30',1)]),source([day('2026-11-10',-1)]),source([day('2026-11-10',1.5)]),source([day('2026-11-10',1,Infinity)]),source([day('2026-11-10',1,-1)]),source([day('2026-11-10',1),day('2026-11-10',2)]),source([],[{asOf:'2026-11-10',totalWords:NaN}]),source([],[{asOf:'2026-11-10'},{asOf:'2026-11-10'}])]){
    const result=model.normalize(data);assert.equal(result.valid,false);assert.equal(result.days.length,0);assert.equal(result.summaries.length,0);
  }
  assert.equal(model.normalize(source([day('2026-11-10',Number.MAX_SAFE_INTEGER+1)])).valid,false);
});
check('snapshot cross-field constraints match the importer and retain known zero',()=>{
  const invalid=[
    {asOf:'2026-11-10',totalWords:null,totalMinutes:null,highestDayWords:null,note:'仅备注'},
    {asOf:'2026-11-10',totalWords:100,highestDayDate:'2026-11-09'},
    {asOf:'2026-11-10',highestDayWords:100,highestDayDate:'2026-11-11'},
    {asOf:'2026-11-10',totalWords:99,highestDayWords:100}
  ];
  for(const snapshot of invalid){const result=model.normalize(source([day('2026-11-10',1)],[snapshot]));assert.equal(result.valid,false);assert.equal(result.days.length,0);assert.equal(result.summaries.length,0);}
  for(const field of ['totalWords','totalMinutes','highestDayWords'])assert.equal(model.normalize(source([],[{asOf:'2026-11-10',[field]:0}])).valid,true);
  assert.equal(model.normalize(source([],[{asOf:'2026-11-10',highestDayWords:100,highestDayDate:'2026-11-10'}])).valid,true);
  assert.equal(model.normalize(source([],[{asOf:'2026-11-10',totalWords:100,highestDayWords:100}])).valid,true);
});
check('notes remain strings and model operations never mutate the input',()=>{
  const data=source([day('2026-11-10',100,1.5,'<img src=x onerror=alert(1)>'),day('2026-11-09',0,null)],[{asOf:'2026-11-10',totalWords:100,note:'手动核对'}]);
  const before=structuredClone(data);Object.freeze(data.days[0]);Object.freeze(data.days);Object.freeze(data.summaries[0]);Object.freeze(data.summaries);Object.freeze(data);
  const normalized=model.normalize(data);model.overview(data,'2026-11-10');model.weekReport(data,'2026-11-10');model.history(data,'2026-11-10');
  assert.deepEqual(data,before);assert.equal(normalized.days[1].note,'<img src=x onerror=alert(1)>');
  normalized.days[1].words=999;assert.equal(data.days[0].words,100);
});
check('manual writing uses a generic provider and preserves explicit sources',()=>{
  assert.equal(model.emptySource().provider,'写作软件');
  assert.equal(model.normalize(model.template()).provider,'写作软件');
  assert.equal(model.normalize({...source(),provider:'另一款写作软件'}).provider,'另一款写作软件');
});
check('the standalone import template contains no example statistics',()=>{
  assert.deepEqual(model.template(),{version:1,source:'manual-writing',days:[],summaries:[]});
  assert.deepEqual(model.template(),JSON.parse(require('node:fs').readFileSync(require('node:path').join(__dirname,'WritingStats.template.json'),'utf8').replace(/^\uFEFF/,'')));
});

const evidenceId='a'.repeat(64);
const evidence={id:evidenceId,sha256:evidenceId,mime:'image/png',filename:'synthetic.png',capturedAt:'2026-11-10T15:00:00+08:00',kind:'weekly-report',description:'Isolated fixture'};
const report=(start='2026-11-02',overrides={})=>({start,end:model.shift(start,6),words:700,durationMinutes:140,outperformedPercent:90,latestWriting:{weekday:4,period:'凌晨',time:'04:56'},highestDayWords:300,highestDayWeekday:2,longestDayMinutes:50,longestDayWeekday:4,trends:{words:'up',durationMinutes:'down',outperformedPercent:'down'},evidenceId,...overrides});
const extended=(reports=[report()],days=[],summaries=[])=>({...source(days,summaries),weeklyReports:reports,historySnapshots:[],evidence:[evidence]});

check('source weeks retain original arrows and late-night labels without recomputation',()=>{
  const data=extended([report('2026-10-26'),report()]),copy=structuredClone(data),normalized=model.normalize(data);
  assert.equal(normalized.valid,true);assert.equal(normalized.weeklyReports[1].outperformedPercent,90);
  assert.equal(normalized.weeklyReports[1].trends.outperformedPercent,'down');
  assert.deepEqual(normalized.weeklyReports[1].latestWriting,{weekday:4,period:'凌晨',time:'04:56'});
  assert.deepEqual(data,copy);
});
check('optional source-week fields stay unknown and a peak can lack a weekday',()=>{
  const row={start:'2026-11-02',end:'2026-11-08',words:700,durationMinutes:140,evidenceId,highestDayWords:300};
  const normalized=model.normalize(extended([row]));assert.equal(normalized.valid,true);
  assert.equal(normalized.weeklyReports[0].outperformedPercent,null);assert.equal(normalized.weeklyReports[0].latestWriting,null);
  assert.equal(normalized.weeklyReports[0].highestDayWeekday,null);assert.deepEqual(normalized.weeklyReports[0].trends,{});
  assert.deepEqual(model.observedDays(extended([row])),[]);
});
check('word and time peaks resolve to their own dates, without distributing weekly totals',()=>{
  const rows=model.observedDays(extended());assert.equal(rows.length,2);
  assert.deepEqual(rows.map(r=>[r.date,r.words,r.durationMinutes]),[['2026-11-04',300,null],['2026-11-06',null,50]]);
  assert.equal(rows[0].wordSource,'weekly-peak');assert.equal(rows[1].durationSource,'weekly-peak');
});
check('calendar and source peaks merge once while preserving provenance',()=>{
  const data=extended([report()],[day('2026-11-04',300,null,'synthetic.png')]),before=structuredClone(data);
  const rows=model.observedDays(data);assert.equal(rows.length,2);assert.equal(rows[0].wordSource,'daily');
  assert.equal(rows[0].facts.length,2);assert.deepEqual(rows[0].evidenceIds,[evidenceId]);assert.deepEqual(data,before);
});
check('conflicting source peaks are exposed rather than overwriting daily values',()=>{
  const rows=model.observedDays(extended([report()],[day('2026-11-04',280)]));
  assert.equal(rows[0].words,280);assert.equal(rows[0].conflicts.length,1);assert.equal(rows[0].wordSource,'daily');
});
check('coverage uses disjoint source weeks plus outside calendar days, never overlapping totals',()=>{
  const data=extended([report()],[day('2026-11-04',300),day('2026-11-09',50)],[{asOf:'2026-11-10',totalWords:1000}]);
  const result=model.reportAnalysis(data,'2026-11-10');
  assert.equal(result.coverage.words,750);assert.equal(result.coverage.gap,250);assert.equal(result.coverage.ratio,.75);
  assert.equal(result.coverage.outsideDays.length,1);assert.equal(result.knownDayWords,350);assert.equal(result.knownDayMinutes,50);
});
check('a cumulative snapshot cannot receive later weekly or daily coverage',()=>{
  const data=extended([report()],[day('2026-11-09',50)],[{asOf:'2026-11-01',totalWords:1000}]);
  const result=model.reportAnalysis(data,'2026-11-10');assert.equal(result.coverage.reportCount,0);assert.equal(result.coverage.words,null);
});
check('source-week comparison is available without a complete set of daily records',()=>{
  const data=extended([report('2026-10-26',{words:350}),report()]);const result=model.weekEvidence(data,'2026-11-10','2026-11-03');
  assert.equal(result.daily.recordedDays,0);assert.equal(result.report.words,700);assert.equal(result.comparison.delta,350);assert.equal(result.comparison.ratio,1);
  assert.equal(result.reconciliation,null);
});
check('matching partial calendar totals do not create zero rows for omitted dates',()=>{
  const data=extended([report('2026-11-02',{words:300,highestDayWords:300})],[day('2026-11-04',300)]);
  const result=model.weekEvidence(data,'2026-11-10','2026-11-03');assert.equal(result.reconciliation.equal,true);assert.equal(result.reconciliation.calendarDays,1);
  assert.equal(model.observedDays(data).find(r=>r.date==='2026-11-05'),undefined);
});
check('weekday averages exclude selectively supplied source-week peaks',()=>{
  const data=extended([report()],[day('2026-11-02',100),day('2026-11-09',0)]),result=model.monthReport(data,'2026-11','2026-11-10');
  assert.equal(result.knownWords,3);assert.equal(result.calendarDays,2);assert.equal(result.weekdays[0].days,2);assert.equal(result.weekdays[0].average,50);
  assert.equal(result.weekdays[2].average,null);assert.equal(result.days.find(r=>r.date==='2026-11-06').row.words,null);
});
check('weekly time and word aggregates preserve ratio-of-sums inputs',()=>{
  const data=extended([report('2026-10-26',{words:100,durationMinutes:100,highestDayWords:null,highestDayWeekday:null,longestDayMinutes:null,longestDayWeekday:null}),report('2026-11-02',{words:50,durationMinutes:5,highestDayWords:null,highestDayWeekday:null,longestDayMinutes:null,longestDayWeekday:null})]);
  const result=model.reportAnalysis(data,'2026-11-10');assert.equal(result.weeklyWords,150);assert.equal(result.weeklyMinutes,105);
  assert.equal(result.weeklyWords/result.weeklyMinutes*60,150/105*60);
});
check('lifetime rounded-hour values and observation date remain unchanged',()=>{
  const data=extended();data.historySnapshots=[{observedOn:'2026-11-10',joinedOn:'2020-01-20',writingDays:101,currentStreakDays:8,longestStreakDays:49,totalHours:156.3,longestDayHours:4.1,hoursPrecision:.1,evidenceId}];
  const result=model.reportAnalysis(data,'2026-11-10').historySnapshot;
  assert.equal(result.totalHours,156.3);assert.equal(result.longestDayHours,4.1);assert.equal(result.hoursPrecision,.1);assert.equal(result.observedOn,'2026-11-10');
});
check('malformed and duplicate source reports fail atomically',()=>{
  for(const rows of [[report(),report()],[report('2026-11-03')],[report('2026-11-02',{end:'2026-11-07'})],[report('2026-11-02',{latestWriting:{weekday:4,period:'凌晨',time:'25:00'}})],[report('2026-11-02',{trends:{words:'flat'}})],[report('2026-11-02',{highestDayWords:701})]])assert.equal(model.normalize(extended(rows)).valid,false);
  const missing=extended();missing.evidence=[];assert.equal(model.normalize(missing).valid,false);
});

check('daily entry distinguishes a blank word count from an explicit zero',()=>{
  assert.equal(model.dayInput({date:'2026-11-10',words:'',durationMinutes:''},'2026-11-10').valid,false);
  assert.deepEqual(model.dayInput({date:'2026-11-10',words:'0',durationMinutes:''},'2026-11-10').value,{date:'2026-11-10',words:0,durationMinutes:null});
});
check('daily entry preserves optional, zero and fractional minute values',()=>{
  for(const [input,expected] of [['',null],[' ',null],['0',0],['0.5',.5],['90.25',90.25]]){
    const parsed=model.dayInput({date:'2026-11-09',words:'1234',durationMinutes:input},'2026-11-10');
    assert.equal(parsed.valid,true);assert.equal(parsed.value.durationMinutes,expected);
  }
});
check('daily entry rejects future dates, malformed dates, unsafe counts and invalid durations',()=>{
  const valid={date:'2026-11-10',words:'100',durationMinutes:'25'};
  for(const change of [{date:'2026-11-11'},{date:'2026-02-30'},{date:''},{words:'-1'},{words:'1.5'},{words:'9007199254740992'},{words:'Infinity'},{durationMinutes:'-1'},{durationMinutes:'NaN'},{durationMinutes:'9007199254740992'}]){
    assert.equal(model.dayInput({...valid,...change},'2026-11-10').valid,false,JSON.stringify(change));
  }
});
check('a saved daily value updates month and daily weeks without altering cumulative or source-week figures',()=>{
  const original=extended([report()],[day('2026-11-09',50)],[{asOf:'2026-11-10',totalWords:1000,totalMinutes:300}]);
  const input=model.dayInput({date:'2026-11-10',words:'250',durationMinutes:'0'},'2026-11-10').value;
  const saved={...original,days:[...original.days,input]};
  assert.equal(model.overview(saved,'2026-11-10').daily.words,250);
  assert.equal(model.overview(saved,'2026-11-10').totalWords.value,1000);
  assert.equal(model.overview(saved,'2026-11-10').totalMinutes.value,300);
  assert.equal(model.weekEvidence(saved,'2026-11-10','2026-11-10').observedWords,300);
  assert.equal(model.reportAnalysis(saved,'2026-11-10').weeklyWords,700);
  assert.equal(model.reportAnalysis(saved,'2026-11-10').weeklyMinutes,140);
  assert.equal(model.monthReport(saved,'2026-11','2026-11-10').calendarDays,2);
  assert.deepEqual(saved.summaries,original.summaries);assert.deepEqual(saved.weeklyReports,original.weeklyReports);
});

console.log(`${checks} WritingModel checks passed.`);
