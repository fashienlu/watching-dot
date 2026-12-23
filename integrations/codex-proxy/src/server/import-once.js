import {createHmac,timingSafeEqual,createHash} from 'node:crypto';
import {readFileSync,writeFileSync,lstatSync,unlinkSync} from 'node:fs';
function approval(file,key,until){
 return createHmac('sha256',key).update('wd-default-v1:'+until+':').update(readFileSync(file)).digest();
}
export function authorize(file,key){
 const until=Date.now()+120000;
 writeFileSync(file+'.import-once',JSON.stringify({until,proof:approval(file,key,until).toString('base64')}),{flag:'wx',mode:0o600,flush:true});
}
export function importVerified(file,key,state){
 const gate=file+'.import-once';
 if(state.keys.length!==4||state.keys.some(k=>k.id==='legacy-default')||state.legacyMigrated!==undefined)throw Error('Unexpected migration baseline');
 const st=lstatSync(gate);
 if(!st.isFile()||st.isSymbolicLink()||st.size>256)throw Error('Invalid migration gate');
 const {until,proof}=JSON.parse(readFileSync(gate,'utf8'));
 if(!Number.isSafeInteger(until)||until<Date.now()||until>Date.now()+120000||!timingSafeEqual(approval(file,key,until),Buffer.from(proof,'base64')))throw Error('Unverified migration');
 unlinkSync(gate);
 state.keys.unshift({id:'legacy-default',label:'默认',createdAt:null,revokedAt:null,history:[],digest:createHash('sha256').update(key).digest('hex'),usage:structuredClone(state.legacyUsage)});
}
