const test=require('node:test'), assert=require('node:assert/strict');
for(const f of ['big-notice-v2/receiver-integrated.cjs','big-notice/receiver.cjs']) {
 const {directPairAllowed:p}=require('./services/devices/mixflip-receiver/legacy-node/'+f);
 test(f,()=>{
  assert.equal(p('100.64.0.31','100.64.0.32'),true);
  for(const pair of [['100.64.0.31',null],['0.0.0.0','100.64.0.32'],['100.64.0.31','8.8.8.8'],['100.64.0.31','100.64.0.31'],['100.64.0.31','*']]) assert.equal(p(...pair),false);
 });
}