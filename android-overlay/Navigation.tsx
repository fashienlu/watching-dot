import React from 'react';
import {AccessibilityInfo, Animated, BackHandler, Easing, Pressable, StyleSheet, Text, View} from 'react-native';

type Props = {dark:boolean; setup:boolean; select:(settings:boolean)=>void; refresh:React.ReactNode};

export function Navigation({dark, setup, select, refresh}:Props) {
  const [open,setOpen] = React.useState(false);
  const [mounted,setMounted] = React.useState(false);
  const [reduce,setReduce] = React.useState(true);
  const slide = React.useRef(new Animated.Value(0)).current;
  const tab = React.useRef(new Animated.Value(Number(setup))).current;
  React.useEffect(()=>{
    let active = true;
    const sub = AccessibilityInfo.addEventListener('reduceMotionChanged',setReduce);
    AccessibilityInfo.isReduceMotionEnabled()?.then(v=>{if(active) setReduce(v)}).catch(()=>{});
    return ()=>{active=false;sub.remove()};
  },[]);
  React.useEffect(()=>{
    if(!open) return;
    const sub=BackHandler.addEventListener('hardwareBackPress',()=>{setOpen(false);return true});
    return ()=>sub.remove();
  },[open]);
  React.useEffect(()=>{
    if(reduce){slide.setValue(Number(open));setMounted(open);return}
    const motion=Animated.timing(slide,{toValue:Number(open),duration:open?230:170,easing:Easing.out(Easing.cubic),useNativeDriver:true});
    motion.start(({finished})=>{if(finished&&!open)setMounted(false)});
    return ()=>motion.stop();
  },[open,reduce,slide]);
  React.useEffect(()=>{
    if(reduce){tab.setValue(Number(setup));return}
    const motion=Animated.timing(tab,{toValue:Number(setup),duration:170,useNativeDriver:true});
    motion.start();
    return ()=>motion.stop();
  },[setup,reduce,tab]);
  const ink=dark?'#f5f7ff':'#16213a';
  const panel=dark?'#252a35':'#ffffff';
  const active=dark?'#354969':'#dfedff';
  const item=(label:string,action:()=>void,current=false)=>(
    <Pressable accessibilityRole="button" accessibilityState={{selected:current}} onPress={action}
      style={({pressed})=>[s.item,{backgroundColor:pressed||current?active:'transparent'}]}>
      <Text style={{color:ink,fontWeight:'600',fontSize:15}}>{label}</Text>
    </Pressable>);
  return <>
    <View style={s.row} importantForAccessibility={mounted?'no-hide-descendants':'auto'}>
      <View style={[s.pill,{backgroundColor:dark?'rgba(39,45,57,.97)':'rgba(255,255,255,.96)',borderColor:dark?'#515867':'#dae2ef'}]}>
        {item('菜单',()=>{setMounted(true);setOpen(true)})}
        {item(setup?'返回聊天':'聊天',()=>select(false),!setup)}
        {item('设置',()=>select(true),setup)}
      </View>
      <Animated.View pointerEvents={setup?'none':'auto'} importantForAccessibility={setup?'no-hide-descendants':'auto'}
        style={{opacity:tab.interpolate({inputRange:[0,1],outputRange:[1,0]}),transform:[{translateY:Animated.multiply(tab,10)}],elevation:4,borderRadius:26,backgroundColor:panel}}>
        {refresh}
      </Animated.View>
    </View>
    {mounted&&<View accessibilityViewIsModal style={StyleSheet.absoluteFill}>
      <Animated.View style={[StyleSheet.absoluteFill,{backgroundColor:'#08142a66',opacity:slide}]}>
        <Pressable accessibilityLabel="关闭菜单" style={StyleSheet.absoluteFill} onPress={()=>setOpen(false)}/>
      </Animated.View>
      <Animated.View style={[s.drawer,{backgroundColor:panel,transform:[{translateX:slide.interpolate({inputRange:[0,1],outputRange:[-300,0]})}]}]}>
        <Text style={{color:ink,fontSize:21,fontWeight:'700',margin:16}}>Watching Dot</Text>
        {item('聊天',()=>{setOpen(false);select(false)},!setup)}
        {item('设置',()=>{setOpen(false);select(true)},setup)}
        {item('关闭',()=>setOpen(false))}
      </Animated.View>
    </View>}
  </>;
}

const s=StyleSheet.create({
  row:{flexDirection:'row',alignItems:'center',justifyContent:'center',gap:10,padding:8},
  pill:{flexDirection:'row',alignItems:'center',borderRadius:36,borderWidth:1,padding:4,elevation:5,flexShrink:1},
  item:{minHeight:48,minWidth:48,flexShrink:1,justifyContent:'center',alignItems:'center',borderRadius:26,paddingHorizontal:12},
  drawer:{height:'100%',width:'82%',maxWidth:300,padding:16,gap:8,borderTopRightRadius:26,borderBottomRightRadius:26},
});
